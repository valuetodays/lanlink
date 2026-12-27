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

fn phase(outbox: &Outbox) -> Phase {
    outbox.last.as_ref().unwrap().phase.get()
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
    assert_eq!(phase(&out), Phase::Requesting);
    drain(&mut out);
    assert_eq!(phase(&out), Phase::Terminal(SendStatus::AckMatched));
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
    assert_eq!(phase(&out), Phase::Accepted(id(2)));
    assert!(!out.submit(&mut log, 7, &peer(), "duplicate", |_| panic!()));
    out.event(event(2, SendStatus::LocalFailure));
    out.event(event(2, SendStatus::AckMatched));
    assert_eq!(phase(&out), Phase::Terminal(SendStatus::LocalFailure));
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
    assert_eq!(phase(&out), Phase::Accepted(id(1)));
    let deadline = out.last.as_ref().unwrap().deadline;
    out.poll(deadline);
    out.event(event(1, SendStatus::AckMatched));
    assert_eq!(phase(&out), Phase::Unknown);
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
        assert_eq!(phase(&out), expected);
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
    assert!(out.interrupted && out.early.is_empty() && out.last.is_none());
    assert!(!out.submit(&mut log, 8, &peer(), "other", |_| panic!()));
    release.send(()).unwrap();
    drain(&mut out);
    assert!(out.last.is_none() && !out.busy());
}
