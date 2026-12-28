//! Native event loop, synthetic input, real device snapshot and IPC.
use super::*;
use crate::inbox::timing::wake::{self, Source, Wake};
use crate::{Desktop, LiveDevices, StatusPanel, dialogs, preferences, shell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use winit::platform::x11::EventLoopBuilderExtX11;

struct Sample {
    start: Instant,
    applied: Option<Instant>,
    missed: usize,
}

struct Window {
    app: Desktop,
    peer: PeerKey,
    epoch: u64,
    commands: mpsc::Receiver<String>,
    active: bool,
    step: usize,
    send_first: bool,
    pasted: bool,
    sample: Option<Sample>,
    wake: Option<Arc<Wake>>,
    expected_wakes: usize,
    repaint: bool,
    requests: usize,
    idle_start: Instant,
    idle_counts: [usize; 2],
    idle_ns: [u128; 2],
    previous: Instant,
    done: Arc<AtomicBool>,
}

impl Window {
    fn position(&self) -> (usize, bool) {
        if self.send_first {
            return (self.step % 11, self.step < 11);
        }
        (self.step / 2, self.step % 2 == 1)
    }

    fn prepare(&mut self, ctx: &egui::Context) {
        if self.sample.is_some() || self.step > 22 {
            return;
        }
        let (index, outgoing) = self.position();
        if !self.pasted {
            let idle = matches!(self.step, 0 | 22);
            let slot = usize::from(self.step == 22);
            let Ok(command) = self.commands.try_recv() else {
                if idle {
                    self.idle_counts[slot] += 1;
                }
                return;
            };
            if idle {
                self.idle_ns[slot] = self.idle_start.elapsed().as_nanos();
            }
            if self.step == 22 {
                assert!(command == "REVOKE");
                self.step += 1;
                marker("E1_ARMED");
                return;
            }
            let direction = if outgoing { "OUT" } else { "IN" };
            assert!(command == format!("{direction} {index}"));
            if outgoing {
                ctx.memory_mut(|m| m.request_focus(egui::Id::new("conversation-draft")));
                ctx.input_mut(|i| {
                    i.focused = true;
                    i.events.push(egui::Event::Paste(format!("测量-{index}")));
                });
                self.pasted = true;
                return;
            }
        }
        timing::arm(self.epoch, index, outgoing);
        let start = Instant::now();
        if outgoing {
            ctx.input_mut(|i| {
                i.focused = true;
                i.events.push(egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            });
        }
        marker("E1_ARMED");
        self.pasted = false;
        self.sample = Some(Sample {
            start,
            applied: None,
            missed: 0,
        });
    }

    fn observe(&mut self, now: Instant, gap: Duration) {
        let (index, outgoing) = self.position();
        let Some(sample) = &mut self.sample else {
            return;
        };
        let inbox = &self.app.devices.native_panel().inbox;
        assert_eq!(inbox.session, Some(self.epoch));
        let direction = if outgoing {
            let matched = Phase::Terminal(SendStatus::AckMatched);
            if inbox.history.phases() != vec![matched; index + 1] {
                return;
            }
            assert_eq!(inbox.outbox.sequence(), index as u64 + 1);
            "OUT"
        } else {
            if inbox.count(&self.peer) != index + 1 {
                return;
            }
            let message = &inbox.history.received().last().unwrap().message;
            assert!(message.session == self.epoch && message.peer == self.peer);
            assert!(message.encoding == TextEncoding::Ascii && message.request_ack);
            assert!(message.packet_number == 500 + 2 * index as u32);
            assert!(message.body == format!("probe-in-{index}"));
            "IN"
        };
        assert_eq!(inbox.history.len(), self.step + 1);
        let model = *sample.applied.get_or_insert(now);
        if !timing::visible() {
            sample.missed += 1;
            return;
        }
        let total = now.duration_since(sample.start).as_nanos();
        let model = model.duration_since(sample.start).as_nanos();
        let gap = gap.as_nanos();
        let missed = sample.missed;
        let [submit, enter, reply, post] = timing::finish(sample.start);
        marker(&format!(
            "E1_{direction} {index} {total} {gap} {submit} {enter} {reply} {post} {model} {missed}"
        ));
        self.sample = None;
        self.step += 1;
        if self.step == 22 {
            self.idle_start = now;
        }
    }
}

impl eframe::App for Window {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let Some(wake) = &self.wake {
            wake.begin_update();
        }
        let previous = std::mem::replace(&mut self.previous, Instant::now());
        let gap = self.previous.duration_since(previous);
        if self.active {
            self.prepare(ctx);
        }
        let before = self.app.devices.native_panel().inbox.history.len();
        timing::reset_visibility();
        self.app.update(ctx, frame);
        let now = Instant::now();
        let panel = self.app.devices.native_panel();
        if self.repaint && panel.inbox.history.len() > before {
            self.requests += 1;
            ctx.request_repaint();
        }
        if !self.active {
            if !panel.native_select(&self.peer) {
                return;
            }
            let inbox = &mut panel.inbox;
            if inbox.worker.is_none() {
                click_receive(&egui::Context::default(), inbox, Pending);
            }
            if inbox.session == Some(self.epoch) && inbox.observed == Some(Active(self.epoch)) {
                self.active = true;
                self.idle_start = now;
                if std::env::var_os("LANLINK_E3_IDLE").is_some() {
                    let task = std::fs::read_link("/proc/thread-self").unwrap();
                    let tid = task.file_name().unwrap().to_str().unwrap();
                    marker(&format!("E3_THREAD {} {tid}", std::process::id()));
                }
                marker("E1_ACTIVE");
            }
        } else if self.step == 23 {
            let inbox = &panel.inbox;
            if inbox.worker.is_none() && !self.done.load(Ordering::Relaxed) {
                // LiveDevices may invalidate and clear the UI error on a watch reset.
                assert!(timing::disconnected());
                match inbox.error {
                    Some(ReceiveError::Disconnected) => marker("E1_DISCONNECT"),
                    None => marker("E1_INVALIDATED"),
                    Some(_) => panic!("unexpected receive error"),
                }
                assert!(inbox.session.is_none() && inbox.history.len() == 0);
                let expected = usize::from(self.repaint) * 22;
                assert_eq!(self.requests, expected);
                marker(&format!("E2_REQUESTS {}", self.requests));
                let count = self.wake.as_ref().map_or(0, |wake| wake.count());
                assert_eq!(count, self.expected_wakes);
                marker(&format!("E2_WAKES {count}"));
                let [before, after] = self.idle_counts;
                let [first, last] = self.idle_ns;
                marker(&format!("E3_UPDATES {before} {first} {after} {last}"));
                marker("E1_RESET");
                self.done.store(true, Ordering::Relaxed);
                self.app.exit_dialog.approve_smoke_exit(ctx);
            }
        } else {
            self.observe(now, gap);
        }
    }
}

#[test]
#[ignore = "private namespace and Xvfb controller only"]
fn native_latency() {
    let scope = private_scope();
    std::panic::set_hook(Box::new(|info| {
        if let Some(at) = info.location() {
            marker(&format!("E1_PANIC {} {}", at.file(), at.line()));
        }
    }));
    let epoch: u64 = std::env::var("LANLINK_E1_EPOCH").unwrap().parse().unwrap();
    assert!((1..=3).contains(&epoch));
    assert_eq!(text::status("native-initial"), Ok(Pending));
    let mode = std::env::var("LANLINK_E1_MS").unwrap();
    let repaint = mode == "append";
    let source = match mode.as_str() {
        "native" | "append" => None,
        "receive" => Some(Source::Receive),
        "reply" => Some(Source::Reply),
        "ack" => Some(Source::Ack),
        "receive-ack" => Some(Source::ReceiveAndAck),
        _ => panic!("unknown repaint experiment"),
    };
    let (tx, commands) = mpsc::sync_channel(1);
    let reader = thread::spawn(move || {
        for _ in 0..23 {
            let mut line = String::new();
            assert!(io::stdin().read_line(&mut line).unwrap() > 0);
            tx.send(line.trim_end().to_owned()).unwrap();
        }
    });
    let done = Arc::new(AtomicBool::new(false));
    let complete = done.clone();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([960.0, 960.0]),
        event_loop_builder: Some(Box::new(|builder| {
            builder.with_any_thread(true);
        })),
        ..Default::default()
    };
    eframe::run_native(
        "LanLink",
        options,
        Box::new(move |cc| {
            let mut shell = shell::Shell::launch(true)?.unwrap();
            shell.connect(&cc.egui_ctx)?;
            let preferences = preferences::Session::open(shell.state_directory());
            let mut panel = StatusPanel::with_output(preferences.output());
            panel.refresh();
            let mut devices = LiveDevices::start(preferences.output());
            preferences.apply(&cc.egui_ctx, devices.message_alerts());
            Ok(Box::new(Window {
                app: Desktop {
                    preferences,
                    shell,
                    panel,
                    devices,
                    status_dialog: dialogs::StatusDialog::default(),
                    exit_dialog: dialogs::ExitDialog::default(),
                    smoke: None,
                    frames: 0,
                },
                peer: PeerKey {
                    interface_scope: scope,
                    endpoint: "192.0.2.2:2425".parse().unwrap(),
                    sender_name: b"allowed".to_vec(),
                    sender_host: b"host".to_vec(),
                },
                epoch,
                commands,
                active: false,
                step: 0,
                send_first: std::env::var_os("LANLINK_FIRST_STREAM").is_some(),
                pasted: false,
                sample: None,
                wake: source.map(|source| Wake::install(&cc.egui_ctx, source)),
                expected_wakes: match source {
                    Some(Source::ReceiveAndAck) => 22,
                    Some(_) => 11,
                    None => 0,
                },
                repaint,
                requests: 0,
                idle_start: Instant::now(),
                idle_counts: [0; 2],
                idle_ns: [0; 2],
                previous: Instant::now(),
                done,
            }))
        }),
    )
    .unwrap();
    assert!(wake::released());
    marker("E1_RETURN");
    assert!(complete.load(Ordering::Relaxed));
    reader.join().unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while text::status("native-closed") != Ok(Closed) {
        assert!(Instant::now() < deadline, "native close deadline");
        thread::sleep(Duration::from_millis(20));
    }
    marker("[PASS] E1b resident conversation cleared after revoke");
}
