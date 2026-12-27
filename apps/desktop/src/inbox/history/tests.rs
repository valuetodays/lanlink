use super::*;
use crate::inbox::tests::{incoming, key};
use crate::inbox::{Inbox, Update};
use lanlink_core::ipc::text::events::TextSendStatusEvent;
use lanlink_core::text_send::{MessageId, SendStatus};
use std::time::{Duration, Instant};

fn send(inbox: &mut Inbox, sequence: u64, status: SendStatus) {
    let id = MessageId {
        session: 7,
        sequence,
    };
    let event = TextSendStatusEvent { id, status };
    let peer = key();
    let body = "same text";
    let started = inbox
        .outbox
        .submit(&mut inbox.history, 7, &peer, body, move |_| Ok(id));
    assert!(started);
    assert!(inbox.apply(Update::Status(event)));
    let end = Instant::now() + Duration::from_secs(3);
    loop {
        inbox.poll();
        let row = inbox.history.rows.back().unwrap();
        let Content::Sent { phase, .. } = &row.content else {
            panic!("missing outgoing message");
        };
        if phase.get() == Phase::Terminal(status) {
            break;
        }
        assert!(Instant::now() < end, "missing terminal result");
        std::thread::yield_now();
    }
}

#[test]
fn three_sends_two_replies_and_exact_peer_switch() {
    let mut inbox = Inbox::default();
    assert!(inbox.apply(Update::Accepted(7)));
    let results = [
        SendStatus::AckMatched,
        SendStatus::LocalFailure,
        SendStatus::OutcomeUnknown,
    ];
    for (index, status) in results.into_iter().enumerate() {
        send(&mut inbox, index as u64 + 1, status);
    }
    for n in [2, 1] {
        assert!(inbox.apply(Update::Message(incoming(key(), n))));
    }
    let mut other = key();
    other.sender_host.push(b'x');
    assert!(inbox.apply(Update::Message(incoming(other.clone(), 9))));
    assert_eq!(inbox.count(&key()), 2);
    assert_eq!(inbox.count(&other), 1);
    let rows = &inbox.history.rows;
    assert_eq!(rows.len(), 6);
    for (index, status) in results.into_iter().enumerate() {
        let Content::Sent { body, phase, .. } = &rows[index].content else {
            panic!("outgoing order changed");
        };
        assert!(body == "same text");
        assert_eq!(phase.get(), Phase::Terminal(status));
    }
    // Replies have earlier wall times and decreasing packet numbers.
    for (index, n) in [2, 1].into_iter().enumerate() {
        let Content::Received(item) = &rows[index + 3].content else {
            panic!("reply order changed");
        };
        assert_eq!(item.message.packet_number, n);
    }
    let ctx = egui::Context::default();
    for target in [key(), other.clone(), key()] {
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| inbox.draw(ui, &target));
        });
        let has_other = output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "fixture-9"));
        assert_eq!(has_other, target == other);
    }
    inbox.reset();
    assert!(inbox.history.rows.is_empty());
    assert!(inbox.apply(Update::Accepted(8)));
    assert_eq!(inbox.history.len(), 0);
}

#[test]
fn bubbles_are_separated_and_multiline_text_is_visible() {
    let mut inbox = Inbox::default();
    assert!(inbox.apply(Update::Accepted(7)));
    assert!(inbox.apply(Update::Message(incoming(key(), 1))));
    let phase = Rc::new(Cell::new(Phase::Denied));
    inbox.history.send(&key(), "line 1\nline 2", phase);
    let ctx = egui::Context::default();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.set_max_width(420.0);
            inbox.draw(ui, &key());
        });
    });
    let position = |body: &str| {
        output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == body => Some(t.pos),
            _ => None,
        })
    };
    let incoming = position("fixture-1").unwrap();
    let outgoing = position("line 1\nline 2").unwrap();
    assert!(outgoing.x > incoming.x && outgoing.y > incoming.y);
    assert!(position(Phase::Denied.label()).is_some());
}

#[test]
fn direction_limits_are_independent_and_keep_pending_status() {
    let mut history = History::default();
    for n in 0..RECENT {
        history.send(&key(), &n.to_string(), Rc::new(Cell::new(Phase::Denied)));
    }
    let pending = Rc::new(Cell::new(Phase::Requesting));
    history.send(&key(), "pending", Rc::clone(&pending));
    for n in 0..=RECENT as u32 {
        history.receive(incoming(key(), n));
    }
    assert!(history.evicted);
    assert_eq!(history.len(), RECENT * 2);
    assert_eq!(history.received().next().unwrap().message.packet_number, 1);
    let first = &history.rows[0].content;
    assert!(matches!(first, Content::Sent { body, .. } if body == "1"));
    pending.set(Phase::Unknown);
    let pinned = &history.rows[RECENT - 1].content;
    assert!(matches!(pinned, Content::Sent { phase, .. } if phase.get() == Phase::Unknown));
}

#[test]
fn local_date_rollover_and_explicit_utc_fallback() {
    let time = OffsetDateTime::from_unix_timestamp(23 * 3600).unwrap();
    let east = UtcOffset::from_hms(8, 0, 0).unwrap();
    assert_eq!(timestamp(time, Some(east)), "1970-01-02 07:00:00");
    assert_eq!(timestamp(time, None), "1970-01-01 23:00:00 UTC");
}

#[test]
fn unread_is_local_to_retained_messages_and_the_focused_conversation() {
    let mut inbox = Inbox::default();
    assert!(inbox.apply(Update::Accepted(7)));
    let mut other = key();
    other.interface_scope += 1;
    for n in 0..RECENT as u32 {
        assert!(inbox.apply(Update::Message(incoming(other.clone(), n))));
    }
    assert!(inbox.apply(Update::Message(incoming(key(), 0))));
    send(&mut inbox, 1, SendStatus::AckMatched);
    assert_eq!(inbox.unread(&key()), 1);
    assert_eq!(inbox.unread(&other), RECENT - 1);
    let ctx = egui::Context::default();
    let draw = |focused, enabled: bool| {
        let input = egui::RawInput {
            focused,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                if !enabled {
                    ui.disable();
                }
                inbox.draw(ui, &key());
            });
        });
    };
    draw(false, true);
    draw(true, false);
    assert_eq!(inbox.unread(&key()), 1);
    draw(true, true);
    assert_eq!(inbox.unread(&key()), 0);
    assert_eq!(inbox.unread(&other), RECENT - 1);
    inbox.reset();
    assert_eq!(inbox.unread(&other), 0);
}

#[test]
fn oldest_in_flight_row_survives_outbound_eviction() {
    let mut history = History::default();
    let first = Rc::new(Cell::new(Phase::Requesting));
    history.send(&key(), "waiting", Rc::clone(&first));
    for _ in 0..RECENT {
        history.send(&key(), "done", Rc::new(Cell::new(Phase::Denied)));
    }
    assert_eq!(history.len(), RECENT);
    assert_eq!(history.phases()[0], Phase::Requesting);
    first.set(Phase::Unknown);
    history.send(&key(), "another", Rc::new(Cell::new(Phase::Denied)));
    assert!(history.phases().iter().all(|p| *p == Phase::Denied));
}
