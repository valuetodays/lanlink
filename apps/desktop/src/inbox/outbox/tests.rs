use super::*;
use crate::inbox::Update;
use lanlink_core::ipc::text::TextAvailability::{Active, Closed, Disabled, Pending};
use std::time::Duration;

fn peer() -> PeerKey {
    PeerKey {
        interface_scope: 2,
        endpoint: "192.0.2.2:2425".parse().unwrap(),
        sender_name: b"allowed".to_vec(),
        sender_host: b"host".to_vec(),
    }
}

fn id(sequence: u64) -> MessageId {
    MessageId {
        session: 7,
        sequence,
    }
}

fn event(sequence: u64, status: SendStatus) -> TextSendStatusEvent {
    TextSendStatusEvent {
        id: id(sequence),
        status,
    }
}

fn drain(outbox: &mut Outbox) {
    let end = Instant::now() + Duration::from_secs(3);
    while outbox.pending.is_some() {
        assert!(Instant::now() < end);
        outbox.poll(Instant::now());
        thread::yield_now();
    }
}

fn phase(log: &History) -> Phase {
    *log.phases().last().unwrap()
}

#[test]
fn requires_online_and_same_active_subscription() {
    let mut inbox = Inbox::default();
    let (release, wait) = sync_channel(1);
    inbox.start(move |_, _| {
        let _ = wait.recv_timeout(Duration::from_secs(3));
        Ok(())
    });
    assert!(inbox.apply(Update::Accepted(7)));
    let states = [
        None,
        Some(Disabled),
        Some(Pending),
        Some(Closed),
        Some(Active(8)),
    ];
    for state in states {
        inbox.observed = state;
        assert_eq!(inbox.send_session(true), None);
    }
    inbox.observed = Some(Active(7));
    assert_eq!(inbox.send_session(false), None);
    assert_eq!(inbox.send_session(true), Some(7));
    inbox.reset();
    assert_eq!(inbox.send_session(true), None);
    release.send(()).unwrap();
}

#[test]
fn offline_enter_is_not_replayed_when_the_device_returns() {
    let ctx = egui::Context::default();
    let key = peer();
    let mut inbox = Inbox::default();
    let (release, wait) = sync_channel(1);
    inbox.start(move |_, _| {
        let _ = wait.recv_timeout(Duration::from_secs(5));
        Ok(())
    });
    assert!(inbox.apply(Update::Accepted(7)));
    inbox.observed = Some(Active(7));
    let mut frame = |draft: &mut Draft, online, events| {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                inbox.compose(ui, &key, online, draft);
            });
        });
        assert!(inbox.history.phases().is_empty());
        assert!(!inbox.outbox.busy());
        output.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(t) => matches!(t.galley.text(), "Send" | "Send again"),
            _ => false,
        })
    };
    let editor = egui::Id::new("conversation-draft");
    for retry in [false, true] {
        let mut draft = Draft::default();
        draft.bind(&ctx, Some(&key));
        if retry {
            assert!(draft.stage_retry(&ctx, &key, "fixture"));
        }
        assert!(frame(&mut draft, true, vec![]));
        ctx.memory_mut(|memory| memory.request_focus(editor));
        if !retry {
            let paste = egui::Event::Paste("fixture".into());
            assert!(frame(&mut draft, true, vec![paste]));
        }
        let enter = |pressed| egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let keys = vec![enter(true), enter(false)];
        assert!(!frame(&mut draft, false, keys));
        assert!(ctx.memory(|memory| memory.has_focus(editor)));
        assert!(frame(&mut draft, true, vec![]));
        assert!(draft.text_for(&key) == Some("fixture"));
        assert_eq!(draft.retrying(), retry);
    }
    release.send(()).unwrap();
}

#[test]
fn recovery_guidance_separates_unavailable_closed_and_unsubscribed() {
    let mut inbox = Inbox::default();
    assert!(inbox.subscription_hint().contains("Check messaging"));
    inbox.observed = Some(Disabled);
    assert!(inbox.subscription_hint().contains("disabled"));
    inbox.observed = Some(Closed);
    assert!(inbox.subscription_hint().contains("new authorized session"));
    for state in [Pending, Active(7)] {
        inbox.observed = Some(state);
        assert!(inbox.subscription_hint().contains("Start receiving"));
        assert_eq!(inbox.send_session(true), None);
    }
}

#[test]
fn one_request_exact_target_and_early_terminal() {
    let mut out = Outbox::default();
    let mut log = History::default();
    let never = |_| panic!("unexpected send");
    assert!(!out.submit(&mut log, 7, &peer(), "  \n", never));
    assert!(!out.submit(&mut log, 0, &peer(), "draft", never));
    assert!(out.submit(&mut log, 7, &peer(), "你好\n", |request| {
        assert!(request.peer == peer());
        assert_eq!(request.session, 7);
        assert_eq!(request.encoding, TextEncoding::Utf8);
        assert!(request.request_ack && request.body == "你好\n");
        Ok(id(3))
    }));
    assert!(!out.submit(&mut log, 7, &peer(), "duplicate", never));
    out.event(event(1, SendStatus::LocalFailure));
    out.event(event(3, SendStatus::AckMatched));
    assert_eq!(phase(&log), Phase::Requesting);
    drain(&mut out);
    assert_eq!(phase(&log), Phase::Terminal(SendStatus::AckMatched));
    assert!(out.early.is_empty() && !out.busy());
}

#[test]
fn accepted_is_not_ack_and_only_matching_terminal_can_finish() {
    let mut out = Outbox::default();
    let mut log = History::default();
    assert!(out.submit(&mut log, 7, &peer(), "draft", |_| Ok(id(2))));
    drain(&mut out);
    let mut stale = event(2, SendStatus::AckMatched);
    stale.id.session = 6;
    out.event(stale);
    out.event(event(2, SendStatus::WaitingForAck));
    out.event(event(1, SendStatus::AckMatched));
    assert_eq!(phase(&log), Phase::Accepted(id(2)));
    assert!(!out.busy());
    out.event(event(2, SendStatus::LocalFailure));
    out.event(event(2, SendStatus::AckMatched));
    assert_eq!(phase(&log), Phase::Terminal(SendStatus::LocalFailure));
}

#[test]
fn bounded_early_events_and_missing_result_become_unknown() {
    let mut out = Outbox::default();
    let mut log = History::default();
    assert!(out.submit(&mut log, 7, &peer(), "draft", |_| Ok(id(1))));
    for n in 1..=MAILBOX as u64 + 1 {
        out.event(event(n, SendStatus::AckMatched));
    }
    assert_eq!(out.early.len(), MAILBOX);
    drain(&mut out);
    assert_eq!(phase(&log), Phase::Accepted(id(1)));
    let deadline = out.waiting[&id(1)].deadline;
    out.poll(deadline);
    out.event(event(1, SendStatus::AckMatched));
    assert_eq!(phase(&log), Phase::Unknown);
    assert!(!out.busy());
}

#[test]
fn denial_and_ambiguous_reply_never_claim_success() {
    let stale = MessageId {
        session: 1,
        sequence: 1,
    };
    for (reply, expected) in [
        (Err(ErrorCode::AccessDenied), Phase::Denied),
        (Err(ErrorCode::Timeout), Phase::Unknown),
        (Ok(id(0)), Phase::Unknown),
        (Ok(stale), Phase::Unknown),
    ] {
        let mut out = Outbox::default();
        let mut log = History::default();
        assert!(out.submit(&mut log, 7, &peer(), "draft", move |_| reply));
        out.event(event(1, SendStatus::AckMatched));
        drain(&mut out);
        assert_eq!(phase(&log), expected);
        assert!(out.early.is_empty());
    }
}

#[test]
fn reset_discards_late_reply_without_reusing_worker_slot() {
    let mut out = Outbox::default();
    let mut log = History::default();
    let (release, wait) = sync_channel(1);
    assert!(out.submit(&mut log, 7, &peer(), "draft", move |_| {
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        Ok(id(1))
    }));
    out.event(event(1, SendStatus::AckMatched));
    out.reset();
    assert!(out.interrupted && out.early.is_empty() && out.requesting.is_none());
    assert!(!out.submit(&mut log, 8, &peer(), "other", |_| panic!()));
    release.send(()).unwrap();
    drain(&mut out);
    assert!(out.requesting.is_none() && !out.busy());
}

#[test]
fn accepted_sends_finish_independently_and_release_capacity() {
    let mut out = Outbox::default();
    let mut log = History::default();
    for sequence in 1..=IN_FLIGHT as u64 {
        let send = move |_| Ok(id(sequence));
        assert!(out.submit(&mut log, 7, &peer(), "same", send));
        drain(&mut out);
    }
    assert!(out.busy());
    assert!(!out.submit(&mut log, 7, &peer(), "full", |_| panic!()));
    assert_eq!(log.len(), IN_FLIGHT);
    out.event(event(3, SendStatus::AckMatched));
    out.event(event(1, SendStatus::LocalFailure));
    out.event(event(1, SendStatus::AckMatched));
    assert!(!out.busy());
    let phases = log.phases();
    assert_eq!(phases[0], Phase::Terminal(SendStatus::LocalFailure));
    assert_eq!(phases[1], Phase::Accepted(id(2)));
    assert_eq!(phases[2], Phase::Terminal(SendStatus::AckMatched));
    assert!(out.submit(&mut log, 7, &peer(), "reused", |_| Ok(id(3))));
    drain(&mut out);
    assert_eq!(phase(&log), Phase::Unknown);
    out.reset();
    assert!(out.interrupted && out.waiting.is_empty());
}

#[test]
fn prior_timeout_and_ack_progress_during_next_request() {
    let mut out = Outbox::default();
    let mut log = History::default();
    for sequence in [1, 2] {
        let send = move |_| Ok(id(sequence));
        assert!(out.submit(&mut log, 7, &peer(), "old", send));
        drain(&mut out);
    }
    let (release, wait) = sync_channel(1);
    let send = move |_| {
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        Ok(id(3))
    };
    assert!(out.submit(&mut log, 7, &peer(), "new", send));
    out.event(event(2, SendStatus::AckMatched));
    out.event(event(3, SendStatus::LocalFailure));
    out.poll(out.waiting[&id(1)].deadline);
    out.event(event(1, SendStatus::AckMatched));
    assert_eq!(log.phases()[0], Phase::Unknown);
    assert_eq!(log.phases()[1], Phase::Terminal(SendStatus::AckMatched));
    assert_eq!(phase(&log), Phase::Requesting);
    release.send(()).unwrap();
    drain(&mut out);
    assert_eq!(phase(&log), Phase::Terminal(SendStatus::LocalFailure));
}

#[test]
fn ambiguous_reply_and_disconnect_in_one_poll_keep_only_the_warning() {
    use crate::inbox::{ReceiveError, Worker};

    let mut inbox = Inbox::default();
    let (_updates, updates) = sync_channel(1);
    let (end, ended) = sync_channel(1);
    inbox.worker = Some(Worker {
        cancel: Default::default(),
        updates,
        ended,
    });
    assert!(inbox.apply(Update::Accepted(7)));
    let phase = Rc::new(Cell::new(Phase::Requesting));
    inbox.history.send(&peer(), "draft", Rc::clone(&phase));
    let (reply, pending) = sync_channel(1);
    inbox.outbox.requesting = Some((7, Rc::clone(&phase)));
    inbox.outbox.pending = Some(pending);
    reply.send(Err(ErrorCode::Timeout)).unwrap();
    end.send(ReceiveError::Disconnected).unwrap();

    assert!(inbox.poll());
    assert_eq!(phase.get(), Phase::Unknown);
    assert_eq!(inbox.error, Some(ReceiveError::Disconnected));
    assert!(inbox.worker.is_none() && inbox.session.is_none());
    assert!(inbox.outbox.pending.is_none() && inbox.outbox.waiting.is_empty());
    assert_eq!(inbox.history.len(), 0);
    assert!(inbox.take_clear_drafts());
    assert!(inbox.outbox.interrupted);
    inbox.reset();
    assert!(inbox.outbox.interrupted && !inbox.take_clear_drafts());
}

#[test]
fn clearing_history_distinguishes_unknown_from_definite_results() {
    for (status, warn) in [
        (SendStatus::OutcomeUnknown, true),
        (SendStatus::AckMatched, false),
        (SendStatus::SentWithoutAck, false),
        (SendStatus::ExpiredUnsent, false),
        (SendStatus::CancelledUnsent, false),
        (SendStatus::LocalFailure, false),
    ] {
        let mut inbox = Inbox::default();
        assert!(inbox.apply(Update::Accepted(7)));
        for (sequence, result) in [(1, status), (2, SendStatus::AckMatched)] {
            let send = move |_| Ok(id(sequence));
            let out = &mut inbox.outbox;
            assert!(out.submit(&mut inbox.history, 7, &peer(), "draft", send));
            drain(out);
            out.event(event(sequence, result));
        }
        assert!(inbox.outbox.waiting.is_empty());
        inbox.reset();
        assert_eq!(inbox.outbox.interrupted, warn, "{status:?}");
        assert_eq!(inbox.history.len(), 0);
    }
}

#[test]
fn local_deadline_without_pending_work_still_warns_on_reset() {
    let mut inbox = Inbox::default();
    assert!(inbox.apply(Update::Accepted(7)));
    let out = &mut inbox.outbox;
    assert!(out.submit(&mut inbox.history, 7, &peer(), "draft", |_| Ok(id(1))));
    drain(out);
    out.poll(out.waiting[&id(1)].deadline);
    assert_eq!(phase(&inbox.history), Phase::Unknown);
    inbox.reset();
    assert!(inbox.outbox.interrupted);
}

#[test]
fn resource_refusal_does_not_direct_the_user_to_permissions() {
    let mut out = Outbox::default();
    let mut log = History::default();
    let limited = |_| Err(ErrorCode::ResourceLimit);
    assert!(out.submit(&mut log, 7, &peer(), "draft", limited));
    drain(&mut out);
    let result = phase(&log);
    assert!(result.retryable());
    assert_ne!(result.label(), Phase::Denied.label());
    assert!(result.label().contains("resource limit"));
    assert!(!out.busy() && out.waiting.is_empty());
}

#[test]
fn disconnected_submission_is_not_presented_as_a_new_send() {
    let ctx = egui::Context::default();
    let mut draft = Draft::default();
    let key = peer();
    draft.bind(&ctx, Some(&key));
    let mut inbox = Inbox::default();
    let (reply, pending) = sync_channel(1);
    let phase = Rc::new(Cell::new(Phase::Requesting));
    inbox.outbox.requesting = Some((7, Rc::clone(&phase)));
    inbox.outbox.pending = Some(pending);
    let mut frame = |inbox: &mut Inbox| {
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                inbox.controls(ui, None);
                inbox.compose(ui, &key, true, &mut draft);
            });
        });
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let submitting = "Submitting to the daemon...".to_owned();
    let draining = "Waiting for the previous send worker to finish.".to_owned();
    assert!(frame(&mut inbox).contains(&submitting));
    inbox.reset();
    let interrupted = frame(&mut inbox);
    assert!(inbox.outbox.busy() && inbox.outbox.interrupted);
    assert!(!interrupted.contains(&submitting));
    assert!(interrupted.contains(&draining));
    let warning = "Send outcome unknown.";
    assert!(interrupted.iter().any(|line| line.starts_with(warning)));
    reply.send(Ok(id(1))).unwrap();
    assert!(!inbox.poll());
    assert!(!inbox.outbox.busy());
    let ready = frame(&mut inbox);
    assert!(!ready.contains(&draining));
    assert!(ready.iter().any(|line| line.starts_with(warning)));
    assert_eq!(phase.get(), Phase::Requesting);
    assert_eq!(inbox.history.len(), 0);
}
