use super::*;
use lanlink_core::ipc::text::TextAvailability::{Active, Closed, Disabled, Pending};
use lanlink_core::ipc::text::events::{TextEventData, TextSendStatusEvent};
use lanlink_core::ipmsg_text::TextEncoding;
use lanlink_core::text_send::{MessageId, SendStatus};
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
pub(crate) mod private_receive;
mod workflow;

pub(crate) fn key() -> PeerKey {
    PeerKey {
        interface_scope: 1,
        endpoint: "192.0.2.2:2425".parse().unwrap(),
        sender_name: b"fixture".to_vec(),
        sender_host: b"host".to_vec(),
    }
}

pub(super) fn incoming(peer: PeerKey, number: u32) -> Incoming {
    Incoming {
        received: SystemTime::UNIX_EPOCH,
        message: TextReceivedEvent {
            session: 7,
            peer,
            packet_number: number,
            encoding: TextEncoding::Utf8,
            body: format!("fixture-{number}"),
            request_ack: true,
        },
    }
}

pub(crate) fn receive_for_sidebar(inbox: &mut Inbox, peer: &PeerKey, number: u32) {
    if inbox.session.is_none() {
        assert!(inbox.apply(Update::Accepted(7)));
    }
    assert!(inbox.apply(Update::Message(incoming(peer.clone(), number))));
}

fn until(inbox: &mut Inbox, done: impl Fn(&Inbox) -> bool) {
    let end = Instant::now() + Duration::from_secs(3);
    while !done(inbox) {
        assert!(Instant::now() < end, "inbox poll deadline");
        inbox.poll();
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn only_pending_queries_candidate_and_denial_never_falls_back() {
    let never = || panic!("unexpected candidate query");
    for state in [Disabled, Closed, Active(0)] {
        assert_eq!(receive::epoch(state, never), Err(ErrorCode::AccessDenied));
    }
    assert_eq!(receive::epoch(Active(7), never), Ok(7));
    assert_eq!(receive::epoch(Pending, || Ok(8)), Ok(8));
    assert_eq!(
        receive::epoch(Pending, || Err(ErrorCode::UnknownMethod)),
        Err(ErrorCode::UnknownMethod)
    );
}

#[test]
fn render_is_passive_and_matches_every_peer_field() {
    let mut inbox = Inbox::default();
    let ctx = egui::Context::default();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            inbox.controls(ui, Some(Pending));
            inbox.controls(ui, Some(Active(7)));
        });
    });
    assert!(inbox.worker.is_none());
    assert!(inbox.apply(Update::Accepted(7)));
    assert!(inbox.apply(Update::Message(incoming(key(), 1))));
    let mut other = key();
    other.sender_host.push(b'x');
    assert!(inbox.apply(Update::Message(incoming(other.clone(), 2))));
    assert_eq!(inbox.count(&key()), 1);
    assert_eq!(inbox.count(&other), 1);
    let mut different = key();
    different.interface_scope += 1;
    assert_eq!(inbox.count(&different), 0);
    let mut renamed = key();
    renamed.sender_name.push(b'y');
    assert_eq!(inbox.count(&renamed), 0);
    let mut moved = key();
    moved.endpoint.set_port(2426);
    assert_eq!(inbox.count(&moved), 0);

    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| inbox.draw(ui, &key()));
    });
    let visible = |body: &str| {
        output.shapes.iter().any(
            |shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == body),
        )
    };
    assert!(visible("fixture-1"));
    assert!(!visible("fixture-2"));
}

#[test]
fn no_message_before_handshake_or_across_epochs_and_no_status_echo() {
    let mut inbox = Inbox::default();
    assert!(!inbox.apply(Update::Message(incoming(key(), 1))));
    assert!(!inbox.apply(Update::Accepted(0)));
    assert!(inbox.apply(Update::Accepted(8)));
    assert!(!inbox.apply(Update::Accepted(7)));
    assert!(!inbox.apply(Update::Message(incoming(key(), 2))));
    assert_eq!(inbox.count(&key()), 0);
    let (tx, rx) = sync_channel(1);
    let data = TextEventData::SendStatus(TextSendStatusEvent {
        id: MessageId {
            session: 8,
            sequence: 1,
        },
        status: SendStatus::AckMatched,
    });
    receive::forward(&tx, data).unwrap();
    assert!(inbox.apply(rx.try_recv().unwrap()));
    assert_eq!(inbox.count(&key()), 0);
    assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
}

#[test]
fn recent_messages_are_bounded_and_in_receive_order() {
    let mut inbox = Inbox::default();
    assert!(inbox.apply(Update::Accepted(7)));
    for n in 1..=RECENT as u32 + 2 {
        assert!(inbox.apply(Update::Message(incoming(key(), n))));
    }
    assert!(inbox.history.evicted);
    assert_eq!(inbox.count(&key()), RECENT);
    for (index, item) in inbox.history.received().enumerate() {
        assert_eq!(item.message.packet_number, index as u32 + 3);
    }
    inbox.reset();
    assert!(inbox.history.len() == 0);
    assert!(!inbox.history.evicted);
}

#[test]
fn stop_discards_late_updates_and_prevents_overlapping_workers() {
    let mut inbox = Inbox::default();
    let (release, wait) = sync_channel(1);
    inbox.start(move |stop, tx| {
        receive::post(tx, Update::Accepted(7))?;
        receive::forward(tx, TextEventData::Received(incoming(key(), 1).message))?;
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(stop.load(Ordering::Relaxed));
        receive::post(tx, Update::Message(incoming(key(), 2)))?;
        Err(ReceiveError::Cancelled)
    });
    until(&mut inbox, |i| i.count(&key()) == 1);
    inbox.reset();
    assert!(inbox.stopping());
    inbox.start(|_, _| panic!("overlapping receive"));
    release.send(()).unwrap();
    until(&mut inbox, |i| i.worker.is_none());
    assert!(inbox.session.is_none() && inbox.history.len() == 0 && inbox.error.is_none());
}

#[test]
fn mailbox_overflow_is_terminal_even_when_there_is_no_free_slot() {
    let mut inbox = Inbox::default();
    let (ready, wait) = sync_channel(1);
    inbox.start(move |_, tx| {
        receive::post(tx, Update::Accepted(7))?;
        for n in 1..MAILBOX as u32 {
            receive::post(tx, Update::Message(incoming(key(), n)))?;
        }
        let result = receive::post(tx, Update::Message(incoming(key(), 100)));
        ready.send(()).unwrap();
        result
    });
    wait.recv_timeout(Duration::from_secs(3)).unwrap();
    until(&mut inbox, |i| i.worker.is_none());
    assert_eq!(inbox.error, Some(ErrorCode::SubscriptionOverflow.into()));
    assert!(inbox.history.len() == 0 && inbox.session.is_none());
    assert!(!inbox.poll());
    assert!(inbox.worker.is_none());
}

#[test]
fn disconnect_clears_display_and_requires_explicit_restart() {
    let mut inbox = Inbox::default();
    let (release, wait) = sync_channel(1);
    inbox.start(move |_, tx| {
        receive::post(tx, Update::Accepted(7))?;
        receive::post(tx, Update::Message(incoming(key(), 1)))?;
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        Err(ReceiveError::Disconnected)
    });
    until(&mut inbox, |i| i.count(&key()) == 1);
    release.send(()).unwrap();
    until(&mut inbox, |i| i.worker.is_none());
    assert_eq!(inbox.error, Some(ReceiveError::Disconnected));
    assert!(inbox.history.len() == 0 && inbox.session.is_none());
    assert!(!inbox.poll());
    assert!(inbox.worker.is_none());
}

#[test]
fn only_end_of_subscription_clears_drafts_once() {
    let mut inbox = Inbox::default();
    inbox.reset();
    assert!(!inbox.take_clear_drafts());
    assert!(inbox.apply(Update::Accepted(7)));
    inbox.reset();
    assert!(inbox.take_clear_drafts());
    assert!(!inbox.take_clear_drafts());
}

pub(crate) fn click(
    output: &egui::FullOutput,
    text: &str,
    mut frame: impl FnMut(Vec<egui::Event>),
) {
    let pos = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(label) if label.galley.text() == text => {
                Some(label.pos + label.galley.size() * 0.5)
            }
            _ => None,
        })
        .expect("missing button");
    for pressed in [true, false] {
        let button = egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(pos), button]);
    }
}

#[test]
fn alerts_are_opt_in_coalesced_and_never_replayed() {
    use crate::toast::Alert;
    let mut inbox = Inbox::default();
    assert!(inbox.apply(Update::Accepted(7)));
    assert!(inbox.apply(Update::Message(incoming(key(), 1))));
    assert_eq!(inbox.take_alert(), Alert::Clear);
    inbox.alerts = true;
    assert_eq!(inbox.take_alert(), Alert::Keep);
    for n in [2, 3] {
        assert!(inbox.apply(Update::Message(incoming(key(), n))));
    }
    assert_eq!(inbox.take_alert(), Alert::New);
    assert_eq!(inbox.take_alert(), Alert::Keep);
    assert!(inbox.apply(Update::Message(incoming(key(), 4))));
    let ctx = egui::Context::default();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            inbox.draw(ui, &key());
        });
    });
    assert_eq!(inbox.take_alert(), Alert::Clear);
    assert!(inbox.apply(Update::Message(incoming(key(), 5))));
    inbox.alerts = false;
    assert_eq!(inbox.take_alert(), Alert::Clear);
    inbox.alerts = true;
    assert_eq!(inbox.take_alert(), Alert::Keep);
    inbox.reset();
    assert_eq!(inbox.take_alert(), Alert::Clear);
}
