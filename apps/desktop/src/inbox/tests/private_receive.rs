//! Driven only by the private Linux candidate controller.
use super::*;
use crate::draft::Draft;
use lanlink_ipc::{Method, request, text};
use std::fs;
use std::io::{self, Write};

mod latency;

pub(crate) fn private_scope() -> u32 {
    let role = std::env::var("LANLINK_E3C_SCENARIO").unwrap_or_default();
    assert!(role == "desktop-client", "private Desktop fixture required");
    for (kind, expected, host) in [
        ("net", "LANLINK_E3C_NETNS", "LANLINK_E3C_HOST_NETNS"),
        ("mnt", "LANLINK_E3C_MNTNS", "LANLINK_E3C_HOST_MNTNS"),
    ] {
        let expected = std::env::var(expected).unwrap();
        assert_ne!(expected, std::env::var(host).unwrap());
        let current = fs::read_link(format!("/proc/self/ns/{kind}")).unwrap();
        assert_eq!(current.to_str(), Some(expected.as_str()));
    }
    assert_eq!(lanlink_ipc::linux::effective_uid(), 0);
    let mounts = fs::read_to_string("/proc/self/mountinfo").unwrap();
    assert!(!mounts.contains(" shared:"));
    assert!(mounts.lines().any(|line| {
        line.split_whitespace().nth(4) == Some("/tmp") && line.contains(" - tmpfs ")
    }));
    let routes = fs::read_to_string("/proc/net/route").unwrap();
    for row in routes.lines().skip(1) {
        assert_ne!(row.split_whitespace().nth(1), Some("00000000"));
    }
    let index = std::env::var("LANLINK_C1B2_SCOPE").unwrap();
    index.parse().unwrap()
}

fn controls(
    ctx: &egui::Context,
    inbox: &mut Inbox,
    events: Vec<egui::Event>,
    state: TextAvailability,
) -> egui::FullOutput {
    let input = egui::RawInput {
        events,
        ..Default::default()
    };
    ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| inbox.controls(ui, Some(state)));
    })
}

fn click_receive(ctx: &egui::Context, inbox: &mut Inbox, state: TextAvailability) {
    let output = controls(ctx, inbox, vec![], state);
    assert!(inbox.worker.is_none());
    assert_eq!(text::status("passive"), Ok(state));
    click(&output, "Start receiving", |events| {
        let _ = controls(ctx, inbox, events, state);
    });
    assert!(inbox.worker.is_some());
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Case {
    Desktop,
    Shared,
    Crash,
}

fn send_and_match(ctx: &egui::Context, inbox: &mut Inbox, peer: &PeerKey, case: Case) {
    let mut draft = Draft::default();
    let mut frame = |inbox: &mut Inbox, events| {
        draft.bind(ctx, Some(peer));
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                inbox.controls(ui, Some(Active(1)));
                if let Some(body) = inbox.draw(ui, peer) {
                    assert!(draft.stage_retry(ctx, peer, body));
                }
                inbox.compose(ui, peer, true, &mut draft);
            });
        })
    };
    let _ = frame(inbox, vec![]);
    ctx.memory_mut(|m| m.request_focus(egui::Id::new("conversation-draft")));
    let _ = frame(inbox, vec![egui::Event::Paste("桌面测试".into())]);
    let output = frame(inbox, vec![]);
    click(&output, "Send", |events| {
        let _ = frame(inbox, events);
    });
    use crate::inbox::outbox::Phase::{Accepted, Terminal};
    if case != Case::Desktop {
        let own = Accepted(MessageId {
            session: 1,
            sequence: 1,
        });
        until(inbox, |i| i.history.phases() == [own]);
        println!("SHARED_ACCEPTED");
        io::stdout().flush().unwrap();
        if case == Case::Crash {
            return;
        }
        // The controller sends 203 only after CLI sequence 2 has finished.
        // Its reception places the other sender's terminal event behind us.
        until(inbox, |i| i.count(peer) == 2);
        let last = &inbox.history.received().last().unwrap().message;
        assert_eq!(last.packet_number, 203);
        assert!(last.body == "barrier");
        assert_eq!(inbox.history.phases(), [own]);
        println!("SHARED_STILL_WAITING");
        io::stdout().flush().unwrap();
        let matched = Terminal(SendStatus::AckMatched);
        until(inbox, |i| i.history.phases() == [matched]);
        assert_eq!(inbox.history.len(), 3);
        println!("SHARED_MATCHED");
        io::stdout().flush().unwrap();
        return;
    }
    wait_for_ack(inbox, &mut frame, 1);
    println!("C1C_ACK_MATCHED");
    io::stdout().flush().unwrap();

    // The first Enter confirms a candidate. Only the final Enter may send.
    let tap = |modifiers| {
        [true, false].map(|pressed| egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        })
    };
    let _ = frame(inbox, vec![egui::Event::Text("第二条".into())]);
    let _ = frame(inbox, tap(egui::Modifiers::SHIFT).to_vec());
    let _ = frame(
        inbox,
        vec![
            egui::Event::Ime(egui::ImeEvent::Enabled),
            egui::Event::Ime(egui::ImeEvent::Preedit("zhongwen".into())),
        ],
    );
    let mut confirm = tap(egui::Modifiers::NONE).to_vec();
    confirm.push(egui::Event::Ime(egui::ImeEvent::Commit("中文".into())));
    confirm.push(egui::Event::Ime(egui::ImeEvent::Disabled));
    let _ = frame(inbox, confirm);
    assert_eq!(acks(&frame(inbox, vec![])), 1);
    let _ = frame(inbox, tap(egui::Modifiers::NONE).to_vec());
    assert_eq!(acks(&frame(inbox, vec![])), 1);
    wait_for_ack(inbox, &mut frame, 2);
    assert_eq!(inbox.history.len(), 3);
    assert_eq!(inbox.count(peer), 1);
    println!("[PASS] C1d IME confirmation, multiline Enter send and matched ACK");
    io::stdout().flush().unwrap();

    // Hold both ACKs until the controller observes both datagrams.
    for (index, body) in [(2, "first"), (3, "second")] {
        let _ = frame(inbox, vec![egui::Event::Paste(body.into())]);
        let _ = frame(inbox, tap(egui::Modifiers::NONE).to_vec());
        until(inbox, |i| {
            matches!(i.history.phases().get(index), Some(Accepted(_)))
        });
    }
    println!("D06B_BOTH_ACCEPTED");
    io::stdout().flush().unwrap();
    let matched = Terminal(SendStatus::AckMatched);
    until(inbox, |i| i.history.phases().get(3) == Some(&matched));
    assert!(matches!(inbox.history.phases()[2], Accepted(_)));
    println!("D06B_SECOND_ONLY");
    io::stdout().flush().unwrap();
    until(inbox, |i| i.history.phases().get(2) == Some(&matched));
    assert_eq!(inbox.history.phases(), vec![matched; 4]);
    println!("[PASS] 06B both sends accepted, reverse ACKs matched independently");
    io::stdout().flush().unwrap();

    // Seed only the ambiguous old row. The new attempt goes through real IPC.
    use crate::inbox::outbox::Phase::Unknown;
    use std::cell::Cell;
    use std::rc::Rc;
    let old = Rc::new(Cell::new(Unknown));
    inbox.history.send(peer, "retry-测试", Rc::clone(&old));
    let _ = frame(inbox, vec![]);
    let output = frame(inbox, vec![]);
    click(&output, "Retry", |events| {
        let _ = frame(inbox, events);
    });
    let output = frame(inbox, vec![]);
    assert_eq!(inbox.history.phases().len(), 5);
    click(&output, "Send again", |events| {
        let _ = frame(inbox, events);
    });
    until(inbox, |i| i.history.phases().get(5) == Some(&matched));
    assert_eq!(old.get(), Unknown);
    assert!(draft.text_for(peer) == Some(""));
    println!("[PASS] 06C synthetic unknown row, explicit retry via IPC and independent ACK");
    io::stdout().flush().unwrap();
}

fn acks(output: &egui::FullOutput) -> usize {
    output
        .shapes
        .iter()
        .filter(|s| {
            matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().starts_with("ACK matched."))
        })
        .count()
}

fn wait_for_ack(
    inbox: &mut Inbox,
    frame: &mut impl FnMut(&mut Inbox, Vec<egui::Event>) -> egui::FullOutput,
    expected: usize,
) {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        inbox.poll();
        let output = frame(inbox, vec![]);
        if acks(&output) == expected {
            break;
        }
        assert!(Instant::now() < end, "missing matched ACK in conversation");
        thread::sleep(Duration::from_millis(10));
    }
}

fn visible(ctx: &egui::Context, inbox: &Inbox, peer: &PeerKey) -> bool {
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| inbox.draw(ui, peer));
    });
    output
        .shapes
        .iter()
        .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "peer-fixture"))
}

#[test]
#[ignore = "requires private network, private tmpfs and the candidate controller"]
fn receive_and_revoke() {
    exercise(Case::Desktop);
}

#[test]
#[ignore = "requires the private shared-client controller"]
fn shared_clients() {
    exercise(Case::Shared);
}

#[test]
#[ignore = "requires the private shared-client controller"]
fn shared_crash() {
    exercise(Case::Crash);
}

fn rejoin_while_cli_listens(ctx: &egui::Context, inbox: &mut Inbox) {
    let state = Active(1);
    let output = controls(ctx, inbox, vec![], state);
    click(&output, "Stop and clear", |events| {
        let _ = controls(ctx, inbox, events, state);
    });
    assert!(inbox.stopping() && inbox.session.is_none());
    until(inbox, |i| i.worker.is_none());
    assert!(inbox.error.is_none() && inbox.take_clear_drafts());
    assert_eq!(text::status("after-stop"), Ok(state));

    // Render the active daemon without a local worker before another click.
    let passive = controls(ctx, inbox, vec![], state);
    assert!(inbox.worker.is_none() && inbox.session.is_none());
    let inactive = passive.shapes.iter().any(|shape| match &shape.shape {
        egui::Shape::Text(t) => t.galley.text() == "Desktop is not subscribed.",
        _ => false,
    });
    assert!(inactive);
    click_receive(ctx, inbox, state);
    until(inbox, |i| i.session == Some(1));
    assert_eq!(text::status("after-rejoin"), Ok(state));
    println!("[PASS] 06S Desktop stopped, CLI held Active, explicit Desktop rejoin");
}

fn exercise(case: Case) {
    let mut peer = PeerKey {
        interface_scope: private_scope(),
        endpoint: "192.0.2.2:2425".parse().unwrap(),
        sender_name: b"allowed".to_vec(),
        sender_host: b"host".to_vec(),
    };
    let ctx = egui::Context::default();
    let mut inbox = Inbox::default();
    let state = match case {
        Case::Desktop => Pending,
        Case::Shared | Case::Crash => Active(1),
    };
    assert_eq!(text::status("initial"), Ok(state));
    click_receive(&ctx, &mut inbox, state);
    until(&mut inbox, |i| {
        i.session == Some(1) && text::status("active") == Ok(Active(1))
    });
    if case == Case::Shared {
        rejoin_while_cli_listens(&ctx, &mut inbox);
    }
    println!("C1B2_ACTIVE");
    io::stdout().flush().unwrap();

    until(&mut inbox, |i| i.count(&peer) == 1);
    assert_eq!(inbox.history.len(), 1);
    let item = &inbox.history.received().next().unwrap().message;
    assert_eq!(item.session, 1);
    assert_eq!(item.packet_number, 201);
    assert_eq!(item.encoding, TextEncoding::Ascii);
    assert!(item.request_ack && item.body == "peer-fixture");
    assert!(visible(&ctx, &inbox, &peer));
    peer.sender_host.push(b'x');
    assert!(!visible(&ctx, &inbox, &peer));
    peer.sender_host.pop();
    println!("C1B2_RENDERED");
    io::stdout().flush().unwrap();

    if case != Case::Desktop {
        let mut line = String::new();
        io::stdin().read_line(&mut line).unwrap();
        assert_eq!(line, "SEND\n");
    }
    send_and_match(&ctx, &mut inbox, &peer, case);
    until(&mut inbox, |i| i.worker.is_none());
    assert_eq!(inbox.error, Some(ReceiveError::Disconnected));
    assert!(inbox.session.is_none() && inbox.history.len() == 0);
    assert!(!visible(&ctx, &inbox, &peer));
    if case == Case::Crash {
        assert!(inbox.outbox.interrupted && inbox.take_clear_drafts());
        assert_eq!(text::status("gone"), Err(ErrorCode::NotRunning));
        println!("[PASS] shared crash cleared unconfirmed send");
        return;
    }
    until(&mut inbox, |_| text::status("closed") == Ok(Closed));
    let stop = Method::Stop;
    assert_eq!(request(stop, "finish"), Ok(stop.expected_state()));
    println!("[PASS] C1b2 explicit click, peer rendering and stream cleanup");
}
