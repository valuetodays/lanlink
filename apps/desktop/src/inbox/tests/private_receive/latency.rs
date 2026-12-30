//! Resident headless conversation timing, only under the private controller.
use super::{click_receive, private_scope};
use crate::draft::Draft;
use crate::inbox::outbox::Phase;
use crate::inbox::tests::{click, until};
use crate::inbox::{Inbox, ReceiveError, timing};
use eframe::egui;
use lanlink_core::ipc::text::TextAvailability::{Active, Closed, Pending};
use lanlink_core::ipmsg_text::TextEncoding;
use lanlink_core::peer_table::PeerKey;
use lanlink_core::text_send::SendStatus;
use lanlink_ipc::text;
use std::io::{self, Write};
use std::thread;
use std::time::{Duration, Instant};

mod native;

struct Conversation {
    ctx: egui::Context,
    inbox: Inbox,
    draft: Draft,
    peer: PeerKey,
    epoch: u64,
    cadence: Duration,
    polled: Instant,
}

impl Conversation {
    fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        self.inbox.poll();
        self.polled = Instant::now();
        self.draft.bind(&self.ctx, Some(&self.peer));
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                self.inbox.controls(ui, Some(Active(self.epoch)));
                assert!(self.inbox.draw(ui, &self.peer).is_none());
                self.inbox.compose(ui, &self.peer, true, &mut self.draft);
            });
        })
    }

    fn wait_output(
        &mut self,
        started: Instant,
        mut previous: Instant,
        model: impl Fn(&Inbox) -> bool,
        body: &str,
        ack: bool,
    ) -> String {
        let mut applied = None;
        let mut missed = 0;
        loop {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "conversation output deadline"
            );
            thread::sleep(self.cadence.saturating_sub(previous.elapsed()));
            let now = Instant::now();
            let gap = now.duration_since(previous);
            previous = now;
            let output = self.frame(vec![]);
            if !model(&self.inbox) {
                assert!(applied.is_none());
                continue;
            }
            let at = applied.get_or_insert(self.polled);
            if !has_label(&output, body, ack) {
                missed += 1;
                continue;
            }
            let total = started.elapsed().as_nanos();
            let model_ns = at.checked_duration_since(started).unwrap().as_nanos();
            let [submit, enter, reply, post] = timing::finish(started);
            let frame = gap.as_nanos();
            return format!("{total} {frame} {submit} {enter} {reply} {post} {model_ns} {missed}");
        }
    }
}

fn has_label(output: &egui::FullOutput, body: &str, ack: bool) -> bool {
    let mut texts = output.shapes.iter().filter_map(|clipped| {
        if let egui::Shape::Text(label) = &clipped.shape {
            let rect = egui::Rect::from_min_size(label.pos, label.galley.size());
            if clipped.clip_rect.intersects(rect) {
                return Some(label);
            }
        }
        None
    });
    let Some(message) = texts.clone().find(|label| label.galley.text() == body) else {
        return false;
    };
    if !ack {
        return true;
    }
    texts.any(|label| {
        label.pos.y >= message.pos.y && label.galley.text().starts_with("ACK matched.")
    })
}

fn expect_command(expected: &str) {
    let mut line = String::new();
    io::stdin().read_line(&mut line).unwrap();
    assert!(line.trim_end() == expected, "unexpected latency command");
}

fn marker(line: &str) {
    println!("{line}");
    io::stdout().flush().unwrap();
}

#[test]
#[ignore = "requires private namespace, temporary account and candidate controller"]
fn resident_latency() {
    let scope = private_scope();
    let epoch: u64 = std::env::var("LANLINK_E1_EPOCH").unwrap().parse().unwrap();
    assert!((1..=3).contains(&epoch));
    assert_eq!(text::status("e1-initial"), Ok(Pending));
    let ms: u64 = std::env::var("LANLINK_E1_MS").unwrap().parse().unwrap();
    assert!(matches!(ms, 10 | 100));
    let mut conversation = Conversation {
        cadence: Duration::from_millis(ms),
        polled: Instant::now(),
        ctx: egui::Context::default(),
        inbox: Inbox::default(),
        draft: Draft::default(),
        peer: PeerKey {
            interface_scope: scope,
            endpoint: "192.0.2.2:2425".parse().unwrap(),
            sender_name: b"allowed".to_vec(),
            sender_host: b"host".to_vec(),
        },
        epoch,
    };
    click_receive(&conversation.ctx, &mut conversation.inbox, Pending);
    until(&mut conversation.inbox, |inbox| {
        inbox.session == Some(epoch) && text::status("e1-active") == Ok(Active(epoch))
    });
    marker("E1_ACTIVE");
    for index in 0..11 {
        expect_command(&format!("IN {index}"));
        let incoming = format!("probe-in-{index}");
        let previous = Instant::now();
        let _ = conversation.frame(vec![]);
        timing::arm(epoch, index, false);
        let started = Instant::now();
        marker("E1_ARMED");
        let peer = conversation.peer.clone();
        let received = |inbox: &Inbox| inbox.count(&peer) == index + 1;
        let row = conversation.wait_output(started, previous, received, &incoming, false);
        let message = &conversation
            .inbox
            .history
            .received()
            .last()
            .unwrap()
            .message;
        assert!(message.session == epoch);
        assert!(message.packet_number == 500 + 2 * index as u32);
        assert!(message.peer == peer);
        assert!(message.encoding == TextEncoding::Ascii && message.request_ack);
        assert!(message.body == incoming);
        assert_eq!(conversation.inbox.history.len(), 2 * index + 1);
        marker(&format!("E1_IN {index} {row}"));

        expect_command(&format!("OUT {index}"));
        let body = format!("测量-{index}");
        conversation
            .ctx
            .memory_mut(|m| m.request_focus(egui::Id::new("conversation-draft")));
        let _ = conversation.frame(vec![egui::Event::Paste(body.clone())]);
        assert!(conversation.draft.text_for(&peer) == Some(body.as_str()));
        let output = conversation.frame(vec![]);
        timing::arm(epoch, index, true);
        marker("E1_ARMED");
        let started = Instant::now();
        let mut previous = started;
        click(&output, "Send", |events| {
            previous = Instant::now();
            let _ = conversation.frame(events);
        });
        assert_eq!(conversation.inbox.history.len(), 2 * index + 2);
        assert!(conversation.draft.text_for(&peer) == Some(""));
        let matched = Phase::Terminal(SendStatus::AckMatched);
        let done = |inbox: &Inbox| inbox.history.phases() == vec![matched; index + 1];
        let row = conversation.wait_output(started, previous, done, &body, true);
        assert_eq!(conversation.inbox.outbox.sequence(), index as u64 + 1);
        marker(&format!("E1_OUT {index} {row}"));
    }
    expect_command("REVOKE");
    marker("E1_ARMED");
    until(&mut conversation.inbox, |inbox| inbox.worker.is_none());
    assert_eq!(conversation.inbox.error, Some(ReceiveError::Disconnected));
    assert!(conversation.inbox.session.is_none() && conversation.inbox.history.len() == 0);
    until(&mut conversation.inbox, |_| {
        text::status("e1-closed") == Ok(Closed)
    });
    let output = conversation.frame(vec![]);
    assert!(!has_label(&output, "probe-in-10", false));
    assert!(!has_label(&output, "测量-10", true));
    marker("[PASS] E1a resident conversation cleared after revoke");
}

#[test]
#[ignore = "private snapshot contention controller only"]
fn snapshot_contention() {
    use crate::LiveDevices;
    use crate::devices::DeviceView;
    use lanlink_core::ipc::ErrorCode;

    let peer = PeerKey {
        interface_scope: private_scope(),
        endpoint: "192.0.2.2:2425".parse().unwrap(),
        sender_name: b"allowed".to_vec(),
        sender_host: b"host".to_vec(),
    };
    let mut expected = vec![peer.clone()];
    if std::env::var("LANLINK_E4B").as_deref() == Ok("pages") {
        for index in 0..255 {
            expected.push(PeerKey {
                sender_name: format!("pad{index:03}").into_bytes(),
                ..peer.clone()
            });
        }
    }
    let mut devices = LiveDevices::start(Default::default());
    let mut previous = 0;
    let drafts = std::env::var("LANLINK_06G").as_deref() == Ok("drafts");
    for round in 0..=8 {
        if round != 0 {
            expect_command("REFRESH");
            devices.request_refresh();
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut started = false;
        loop {
            assert!(Instant::now() < deadline, "snapshot refresh deadline");
            devices.poll();
            let panel = devices.native_panel();
            started |= panel.busy();
            if started && !panel.busy() {
                match &panel.reading.view {
                    DeviceView::Snapshot(snapshot) => {
                        assert_eq!(snapshot.total(), expected.len());
                        for (row, key) in snapshot.rows().iter().zip(&expected) {
                            assert_eq!(&row.key, key);
                        }
                        assert!(snapshot.id() > previous);
                        previous = snapshot.id();
                        if drafts && round == 0 {
                            crate::devices::draft_ipc::stage(panel, &expected);
                        }
                        marker(&format!("SNAP {previous}"));
                    }
                    DeviceView::Failed(ErrorCode::ResourceLimit) if round != 0 => {
                        marker("SNAP 0");
                    }
                    _ => panic!("unexpected refresh outcome"),
                }
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
    if drafts {
        expect_command("DRAFTS");
        let fresh = crate::devices::draft_ipc::verify(devices.native_panel(), &expected);
        marker(&format!("SNAP {fresh}"));
    }
}
