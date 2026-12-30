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
    assert_eq!(inbox.peers().filter(|peer| **peer == key()).count(), 5);
    assert_eq!(inbox.peers().filter(|peer| **peer == other).count(), 1);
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
        history.receive(incoming(key(), n), false);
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
fn clipped_conversation_keeps_unread_and_alert_until_bottom_is_visible() {
    use crate::toast::Alert;

    let mut inbox = Inbox::default();
    assert!(inbox.apply(Update::Accepted(7)));
    inbox.alerts = true;
    assert!(inbox.apply(Update::Message(incoming(key(), 0))));
    let ctx = egui::Context::default();
    let draw = |inbox: &Inbox, clipped: bool| {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                if clipped {
                    let mut clip = ui.clip_rect();
                    clip.max.y = ui.cursor().top() + 8.0;
                    ui.set_clip_rect(clip);
                }
                inbox.draw(ui, &key());
            });
        });
    };

    draw(&inbox, true);
    assert_eq!(inbox.unread(&key()), 1);
    assert!(inbox.take_alert() == Alert::New);
    draw(&inbox, true);
    assert!(inbox.take_alert() == Alert::Keep);
    draw(&inbox, false);
    assert_eq!(inbox.unread(&key()), 0);
    assert!(inbox.take_alert() == Alert::Clear);
}

#[test]
fn switching_drafts_keeps_unread_when_only_the_bubble_margin_is_visible() {
    use crate::draft::Draft;
    use crate::toast::Alert;

    let a = key();
    let mut b = a.clone();
    b.sender_host.push(b'x');
    let mut inbox = Inbox::default();
    assert!(inbox.apply(Update::Accepted(7)));
    inbox.alerts = true;
    for (peer, number) in [(&a, 1), (&b, 2)] {
        assert!(inbox.apply(Update::Message(incoming(peer.clone(), number))));
    }
    let ctx = egui::Context::default();
    let mut draft = Draft::default();
    for (peer, body) in [(&b, "second"), (&a, "first")] {
        draft.bind(&ctx, Some(peer));
        assert!(draft.stage_retry(&ctx, peer, body));
    }
    let draw = |inbox: &Inbox, draft: &mut Draft, peer: &PeerKey, clipped: bool| {
        draft.bind(&ctx, Some(peer));
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                if clipped {
                    let mut clip = ui.clip_rect();
                    clip.max.x = ui.cursor().left() + 4.0;
                    ui.set_clip_rect(clip);
                }
                assert!(inbox.draw(ui, peer).is_none());
            });
        });
        assert!(draft.retrying());
    };

    draw(&inbox, &mut draft, &a, true);
    assert_eq!((inbox.unread(&a), inbox.unread(&b)), (1, 1));
    assert!(inbox.take_alert() == Alert::New);
    draw(&inbox, &mut draft, &b, false);
    assert!(draft.text_for(&b) == Some("second"));
    assert_eq!((inbox.unread(&a), inbox.unread(&b)), (1, 0));
    assert!(inbox.take_alert() == Alert::Keep);

    let phase = Rc::new(Cell::new(Phase::Denied));
    inbox.history.send(&a, "outgoing", phase);
    draw(&inbox, &mut draft, &a, true);
    assert!(draft.text_for(&a) == Some("first"));
    assert_eq!(inbox.unread(&a), 1);
    assert!(inbox.take_alert() == Alert::Keep);
    draw(&inbox, &mut draft, &a, false);
    assert_eq!(inbox.unread(&a), 0);
    assert!(inbox.take_alert() == Alert::Clear);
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

#[test]
fn copy_only_requests_exact_body_and_retry_only_stages_the_failed_row() {
    let ctx = egui::Context::default();
    let mut history = History::default();
    let body = "one\n二";
    let phase = Rc::new(Cell::new(Phase::Denied));
    history.send(&key(), body, Rc::clone(&phase));
    let frame = |events| {
        let mut retry = None;
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                retry = history.draw(ui, &key());
            });
        });
        (output, retry)
    };
    let (output, retry) = frame(vec![]);
    assert!(retry.is_none() && output.platform_output.commands.is_empty());
    let mut copies = 0;
    crate::inbox::tests::click(&output, "Copy", |events| {
        let (output, retry) = frame(events);
        assert!(retry.is_none());
        for command in output.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = command {
                assert!(text == body);
                copies += 1;
            }
        }
    });
    assert_eq!(copies, 1);
    let mut staged = 0;
    crate::inbox::tests::click(&output, "Retry", |events| {
        let (output, retry) = frame(events);
        assert!(output.platform_output.commands.is_empty());
        if let Some(text) = retry {
            assert!(text == body);
            staged += 1;
        }
    });
    assert_eq!(staged, 1);
    assert_eq!(history.phases(), [Phase::Denied]);
}

#[test]
fn retry_excludes_live_requests_and_successes() {
    let id = MessageId {
        session: 7,
        sequence: 1,
    };
    for phase in [
        Phase::Requesting,
        Phase::Accepted(id),
        Phase::Terminal(SendStatus::AckMatched),
        Phase::Terminal(SendStatus::SentWithoutAck),
    ] {
        assert!(!phase.retryable());
    }
    for phase in [
        Phase::NotStarted,
        Phase::Denied,
        Phase::Unknown,
        Phase::Terminal(SendStatus::LocalFailure),
        Phase::Terminal(SendStatus::ExpiredUnsent),
        Phase::Terminal(SendStatus::CancelledUnsent),
    ] {
        assert!(phase.retryable());
    }
}

#[test]
fn latest_restores_following_after_reading_and_switching_peers() {
    let ctx = egui::Context::default();
    let a = key();
    let mut b = a.clone();
    b.sender_host.push(b'x');
    let mut history = History::default();
    for n in 0..16 {
        history.receive(incoming(a.clone(), n), false);
        history.receive(incoming(b.clone(), n), false);
    }
    let frame = |history: &History, peer: &PeerKey, events, focused| {
        let input = egui::RawInput {
            events,
            focused,
            ..Default::default()
        };
        let mut offset = None;
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let scope = (
                    peer.interface_scope,
                    peer.endpoint,
                    &peer.sender_name,
                    &peer.sender_host,
                );
                let id = ui.make_persistent_id(("conversation", scope));
                assert!(history.draw(ui, peer).is_none());
                offset = egui::containers::scroll_area::State::load(ctx, id);
            });
        });
        (output, offset.unwrap().offset.y)
    };
    let settle = |history: &History, peer: &PeerKey, focused| {
        for _ in 0..40 {
            frame(history, peer, vec![], focused);
        }
        frame(history, peer, vec![], focused)
    };
    let (_, bottom) = settle(&history, &a, true);
    assert!(bottom > 300.0);
    assert_eq!(history.unread(&a), 0);
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 200.0),
        modifiers: egui::Modifiers::NONE,
    };
    let pointer = egui::Event::PointerMoved(egui::pos2(60.0, 120.0));
    frame(&history, &a, vec![pointer, wheel], true);
    let (_, reading) = settle(&history, &a, true);
    assert!(reading > 0.0 && reading < bottom - 50.0);
    history.receive(incoming(a.clone(), 20), false);
    let (_, appended) = settle(&history, &a, true);
    assert!((appended - reading).abs() < 1.0);
    assert_eq!(history.unread(&a), 1);
    let (_, other) = settle(&history, &b, true);
    assert!(other > reading + 50.0);
    assert_eq!(history.unread(&b), 0);
    let (output, back) = settle(&history, &a, true);
    assert!((back - reading).abs() < 1.0);
    assert_eq!(history.unread(&a), 1);

    crate::inbox::tests::click(&output, "Latest", |events| {
        frame(&history, &a, events, true);
    });
    assert_eq!(history.unread(&a), 1);
    let (_, latest) = settle(&history, &a, false);
    assert!(latest > bottom);
    assert_eq!(history.unread(&a), 1);
    settle(&history, &a, true);
    assert_eq!(history.unread(&a), 0);
    history.receive(incoming(a.clone(), 21), false);
    let (_, followed) = settle(&history, &a, true);
    assert!(followed > latest);
    assert_eq!(history.unread(&a), 0);
}
