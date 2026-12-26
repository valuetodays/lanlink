//! Synthetic mixed-subscription fan-out and lifetime regression tests.
use super::*;
use crate::ipc::peer_events::decode_peer_event;
use crate::ipc::subscription::decode_event;
use crate::ipc::text::events::{TextReceivedEvent, TextSendStatusEvent, decode_text_event};
use crate::ipmsg_discovery::MAX_DATAGRAM_BYTES;
use crate::ipmsg_text::TextEncoding;
use crate::peer_table::{ChangeKind, PeerKey};
use crate::text_send::{MessageId, SendStatus};
use std::net::{Ipv4Addr, SocketAddrV4};

const ACTIVE: TextAvailability = TextAvailability::Active(7);

fn peer() -> PeerKey {
    PeerKey {
        interface_scope: 1,
        endpoint: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 2425),
        sender_name: b"peer".to_vec(),
        sender_host: b"host".to_vec(),
    }
}

fn received() -> TextEventData {
    TextEventData::Received(TextReceivedEvent {
        session: 7,
        peer: peer(),
        packet_number: u32::MAX,
        encoding: TextEncoding::Ascii,
        body: "synthetic text".into(),
        request_ack: true,
    })
}

fn status(session: u64, sequence: u64) -> TextEventData {
    TextEventData::SendStatus(TextSendStatusEvent {
        id: MessageId { session, sequence },
        status: SendStatus::OutcomeUnknown,
    })
}

fn next_text(hub: &mut Hub, id: TextSubscriptionId) -> crate::ipc::text::events::TextEvent {
    let wire = hub.pop_text(id, ACTIVE).unwrap().unwrap();
    decode_text_event(&wire, &id.wire_id(), id.session()).unwrap()
}

#[test]
fn explicit_active_epoch_and_no_consumer_refusals() {
    let mut hub = Hub::default();
    let ordinary = hub.subscribe().unwrap();
    for state in [
        TextAvailability::Disabled,
        TextAvailability::Pending,
        TextAvailability::Closed,
        TextAvailability::Active(0),
        TextAvailability::Active(8),
    ] {
        assert_eq!(hub.subscribe_text(7, state), Err(ErrorCode::AccessDenied));
        assert!(!hub.has_live_text_subscriber(state));
        assert_eq!(
            hub.publish_text(state, &received()),
            Err(ErrorCode::AccessDenied)
        );
    }
    assert_eq!(
        hub.subscribe_text(0, TextAvailability::Active(0)),
        Err(ErrorCode::AccessDenied)
    );
    assert_eq!(
        hub.publish_text(ACTIVE, &received()),
        Err(ErrorCode::AccessDenied)
    );
    assert!(!hub.has_live_text_subscriber(ACTIVE));
    assert_eq!(hub.last_event, 0);
    assert_eq!(hub.last_subscription, 1);
    assert_eq!(hub.pop(ordinary), Ok(None));
    let text = hub.subscribe_text(7, ACTIVE).unwrap();
    assert_eq!(text.wire_id(), "s-2");
    assert!(hub.has_live_text_subscriber(ACTIVE));
    assert_eq!(
        hub.publish_text(ACTIVE, &status(8, 1)),
        Err(ErrorCode::AccessDenied)
    );
    assert_eq!(hub.pop_text(text, ACTIVE), Ok(None));
}

#[test]
fn mixed_subscriptions_share_one_capacity() {
    let mut hub = Hub::default();
    let ordinary = hub.subscribe().unwrap();
    let ids: Vec<_> = (1..MAX_SUBSCRIPTIONS)
        .map(|_| hub.subscribe_text(7, ACTIVE).unwrap())
        .collect();
    assert_eq!(hub.subscriptions.len(), MAX_SUBSCRIPTIONS);
    assert_eq!(hub.subscribe(), Err(ErrorCode::ResourceLimit));
    assert_eq!(hub.subscribe_text(7, ACTIVE), Err(ErrorCode::ResourceLimit));
    assert!(hub.unsubscribe_text(ids[0]));
    assert!(!hub.unsubscribe_text(ids[0]));
    let replacement = hub.subscribe().unwrap();
    assert_ne!(replacement.wire_id(), ids[0].wire_id());
    assert!(hub.is_subscribed(ordinary));
    assert!(hub.is_text_subscribed(ids[1]));
    assert_eq!(hub.subscribe_text(7, ACTIVE), Err(ErrorCode::ResourceLimit));
}

#[test]
fn independent_fifo_no_history_and_global_event_order() {
    let mut hub = Hub::default();
    let ordinary = hub.subscribe().unwrap();
    let first = hub.subscribe_text(7, ACTIVE).unwrap();
    assert_eq!(hub.publish_fixture("fixture").unwrap(), "e-1");
    let data = received();
    let outcome = hub.publish_text(ACTIVE, &data).unwrap();
    assert_eq!(outcome.event_id, "e-2");
    assert_eq!((outcome.queued, outcome.overflowed), (1, 0));
    let late = hub.subscribe_text(7, ACTIVE).unwrap();
    assert_eq!(hub.pop_text(late, ACTIVE), Ok(None));
    let change = PeerChange {
        kind: ChangeKind::Discovered,
        key: peer(),
    };
    assert_eq!(hub.publish_peer(&change).unwrap(), "e-3");
    let sent = status(7, u64::MAX);
    let outcome = hub.publish_text(ACTIVE, &sent).unwrap();
    assert_eq!(outcome.event_id, "e-4");
    assert_eq!((outcome.queued, outcome.overflowed), (2, 0));
    let fixture = hub.pop(ordinary).unwrap().unwrap();
    assert_eq!(
        decode_event(&fixture, &ordinary.wire_id())
            .unwrap()
            .event_id,
        "e-1"
    );
    let observation = hub.pop(ordinary).unwrap().unwrap();
    assert_eq!(
        decode_peer_event(&observation, &ordinary.wire_id())
            .unwrap()
            .event_id,
        "e-3"
    );
    assert_eq!(hub.pop(ordinary), Ok(None));
    // The old API cannot read even if given the underlying internal token.
    assert_eq!(hub.pop(first.id), Err(ErrorCode::AccessDenied));
    assert!(!hub.is_subscribed(first.id));
    assert!(!hub.unsubscribe(first.id));
    let event = next_text(&mut hub, first);
    assert_eq!(event.event_id, "e-2");
    assert!(event.data == data);
    for id in [first, late] {
        let event = next_text(&mut hub, id);
        assert_eq!(event.event_id, "e-4");
        assert!(event.data == sent);
        assert_eq!(hub.pop_text(id, ACTIVE), Ok(None));
    }
}

#[test]
fn malformed_text_does_not_partially_publish_or_advance_id() {
    let mut hub = Hub::default();
    let first = hub.subscribe_text(7, ACTIVE).unwrap();
    let second = hub.subscribe_text(7, ACTIVE).unwrap();
    let ordinary = hub.subscribe().unwrap();
    assert_eq!(
        hub.publish_text(ACTIVE, &status(7, 0)),
        Err(ErrorCode::InvalidFrame)
    );
    assert_eq!(hub.last_event, 0);
    for id in [first, second] {
        assert_eq!(hub.pop_text(id, ACTIVE), Ok(None));
    }
    assert_eq!(hub.pop(ordinary), Ok(None));
    assert_eq!(
        hub.publish_text(ACTIVE, &received()).unwrap().event_id,
        "e-1"
    );
}

#[test]
fn slow_text_overflow_is_terminal_and_does_not_block_fast_or_ordinary() {
    let mut hub = Hub::default();
    let slow = hub.subscribe_text(7, ACTIVE).unwrap();
    let fast = hub.subscribe_text(7, ACTIVE).unwrap();
    let ordinary = hub.subscribe().unwrap();
    for _ in 0..MAX_QUEUED_EVENTS {
        let published = hub.publish_text(ACTIVE, &received()).unwrap();
        assert_eq!((published.queued, published.overflowed), (2, 0));
        assert_eq!(next_text(&mut hub, fast).event_id, published.event_id);
    }
    let overflow = hub.publish_text(ACTIVE, &received()).unwrap();
    assert_eq!((overflow.queued, overflow.overflowed), (1, 1));
    assert_eq!(next_text(&mut hub, fast).event_id, overflow.event_id);
    assert_eq!(
        hub.pop_text(slow, ACTIVE),
        Err(ErrorCode::SubscriptionOverflow)
    );
    assert!(hub.subscriptions[&slow.id].frames.is_empty());
    assert_eq!(hub.subscriptions[&slow.id].bytes, 0);
    let after = hub.publish_text(ACTIVE, &status(7, 1)).unwrap();
    assert_eq!((after.queued, after.overflowed), (1, 0));
    assert_eq!(next_text(&mut hub, fast).event_id, after.event_id);
    assert_eq!(
        hub.pop_text(slow, ACTIVE),
        Err(ErrorCode::SubscriptionOverflow)
    );
    assert_eq!(hub.pop(ordinary), Ok(None));
    hub.publish_fixture("still ordinary").unwrap();
    assert!(hub.pop(ordinary).unwrap().is_some());
    assert!(hub.unsubscribe_text(fast));
    assert!(!hub.has_live_text_subscriber(ACTIVE));
    assert_eq!(
        hub.publish_text(ACTIVE, &received()),
        Err(ErrorCode::AccessDenied)
    );
    assert!(hub.unsubscribe_text(slow));
    let recovered = hub.subscribe_text(7, ACTIVE).unwrap();
    assert_eq!(hub.pop_text(recovered, ACTIVE), Ok(None));
}

#[test]
fn text_bytes_count_framing_and_final_consumer_overflow_is_visible() {
    let mut hub = Hub::default();
    let id = hub.subscribe_text(7, ACTIVE).unwrap();
    let overhead = b"1:4294967295:peer:host:288:\0".len();
    let TextEventData::Received(mut value) = received() else {
        unreachable!();
    };
    value.body = "\t".repeat(MAX_DATAGRAM_BYTES - overhead);
    let data = TextEventData::Received(value);
    let first = hub.publish_text(ACTIVE, &data).unwrap();
    assert_eq!((first.queued, first.overflowed), (1, 0));
    let bytes = hub.subscriptions[&id.id].bytes;
    let wire = hub.pop_text(id, ACTIVE).unwrap().unwrap();
    assert_eq!(bytes, wire.len() + FRAME_HEADER_BYTES);
    assert_eq!(hub.subscriptions[&id.id].bytes, 0);
    for count in 0..MAX_QUEUED_EVENTS {
        let before = &hub.subscriptions[&id.id];
        assert_eq!(before.frames.len(), count);
        let prior_bytes = before.bytes;
        let outcome = hub.publish_text(ACTIVE, &data).unwrap();
        if outcome.overflowed != 0 {
            // Count still had room; next framed payload exceeded byte budget.
            let wire = encode_text_event(&id.wire_id(), &outcome.event_id, &data).unwrap();
            assert!(prior_bytes + wire.len() + FRAME_HEADER_BYTES > MAX_QUEUED_BYTES);
            assert_eq!(outcome.queued, 0);
            assert!(!hub.has_live_text_subscriber(ACTIVE));
            assert_eq!(
                hub.pop_text(id, ACTIVE),
                Err(ErrorCode::SubscriptionOverflow)
            );
            assert_eq!(hub.subscriptions[&id.id].bytes, 0);
            return;
        }
    }
    panic!("expected byte limit before a 65th item");
}

#[test]
fn revocation_drops_backlog_and_requires_fresh_explicit_subscribe() {
    let mut hub = Hub::default();
    let ordinary = hub.subscribe().unwrap();
    let id = hub.subscribe_text(7, ACTIVE).unwrap();
    hub.publish_text(ACTIVE, &received()).unwrap();
    hub.publish_fixture("retained ordinary").unwrap();
    for state in [
        TextAvailability::Disabled,
        TextAvailability::Pending,
        TextAvailability::Closed,
        TextAvailability::Active(8),
    ] {
        assert_eq!(hub.pop_text(id, state), Err(ErrorCode::AccessDenied));
        assert!(!hub.has_live_text_subscriber(state));
    }
    assert_eq!(
        hub.subscribe_text(8, TextAvailability::Active(8)),
        Err(ErrorCode::AccessDenied)
    );
    hub.invalidate_text_subscriptions();
    assert!(!hub.is_text_subscribed(id));
    assert_eq!(hub.pop_text(id, ACTIVE), Err(ErrorCode::AccessDenied));
    assert!(hub.is_subscribed(ordinary));
    assert!(hub.pop(ordinary).unwrap().is_some());
    assert_eq!(hub.last_event, 2);
    let new = hub.subscribe_text(8, TextAvailability::Active(8)).unwrap();
    assert_ne!(id.wire_id(), new.wire_id());
    assert_eq!(hub.pop_text(new, TextAvailability::Active(8)), Ok(None));
    assert_eq!(
        hub.publish_text(TextAvailability::Active(8), &received()),
        Err(ErrorCode::AccessDenied)
    );
    let published = hub
        .publish_text(TextAvailability::Active(8), &status(8, 1))
        .unwrap();
    assert_eq!(published.event_id, "e-3");
    hub.invalidate_subscriptions();
    assert!(!hub.is_subscribed(ordinary));
    assert!(!hub.is_text_subscribed(new));
    assert_eq!(
        hub.pop_text(new, TextAvailability::Active(8)),
        Err(ErrorCode::AccessDenied)
    );
}
