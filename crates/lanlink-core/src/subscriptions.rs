//! Single-owner, transport-neutral live fan-out for typed events.
use crate::ipc::peer_events::encode_peer_event;
use crate::ipc::subscription::{MAX_FIXTURE_TEXT_BYTES, encode_event};
use crate::ipc::{ErrorCode, ProtocolError};
use crate::peer_snapshot::valid_key;
use crate::peer_table::PeerChange;
use std::collections::{BTreeMap, VecDeque};

/// Leave one of the 32 candidate IPC connections available for control.
pub const MAX_SUBSCRIPTIONS: usize = 31;
pub const MAX_QUEUED_EVENTS: usize = 64;
pub const MAX_QUEUED_BYTES: usize = 1024 * 1024;
const FRAME_HEADER_BYTES: usize = 4;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SubscriptionId(u64);

impl SubscriptionId {
    pub fn wire_id(self) -> String {
        format!("s-{}", self.0)
    }
}

#[derive(Default)]
struct Queue {
    frames: VecDeque<Vec<u8>>,
    bytes: usize,
    overflow: bool,
}

impl Queue {
    fn push(&mut self, payload: Vec<u8>) {
        if self.overflow {
            return;
        }
        let size = payload.len() + FRAME_HEADER_BYTES;
        if self.frames.len() >= MAX_QUEUED_EVENTS || size > MAX_QUEUED_BYTES - self.bytes {
            // Terminal failure; never silently skip a message and resume.
            self.frames.clear();
            self.bytes = 0;
            self.overflow = true;
            return;
        }
        self.bytes += size;
        self.frames.push_back(payload);
    }

    fn pop(&mut self) -> Result<Option<Vec<u8>>, ErrorCode> {
        if self.overflow {
            return Err(ErrorCode::SubscriptionOverflow);
        }
        let payload = self.frames.pop_front();
        if let Some(ref frame) = payload {
            self.bytes -= frame.len() + FRAME_HEADER_BYTES;
        }
        Ok(payload)
    }
}

/// One daemon owns this state. No I/O, threads, timers or blocking queue sends.
/// Each recipient gets its own FIFO. Caller must unsubscribe on connection exit.
#[derive(Default)]
pub struct Hub {
    subscriptions: BTreeMap<SubscriptionId, Queue>,
    last_subscription: u64,
    last_event: u64,
}

impl Hub {
    pub fn subscribe(&mut self) -> Result<SubscriptionId, ErrorCode> {
        if self.subscriptions.len() >= MAX_SUBSCRIPTIONS {
            return Err(ErrorCode::ResourceLimit);
        }
        self.last_subscription = self
            .last_subscription
            .checked_add(1)
            .ok_or(ErrorCode::ResourceLimit)?;
        let id = SubscriptionId(self.last_subscription);
        self.subscriptions.insert(id, Queue::default());
        Ok(id)
    }

    pub fn unsubscribe(&mut self, id: SubscriptionId) -> bool {
        self.subscriptions.remove(&id).is_some()
    }

    /// Revoke continuity without resetting daemon-local subscription/event IDs.
    /// Session owners must close revoked connections, including in-flight frames.
    pub fn invalidate_subscriptions(&mut self) {
        self.subscriptions.clear();
    }

    pub fn is_subscribed(&self, id: SubscriptionId) -> bool {
        self.subscriptions.contains_key(&id)
    }

    /// Publish to subscribers present at this call; no replay/history.
    /// Returns the daemon-local event ID even with zero subscribers.
    pub fn publish_fixture(&mut self, text: &str) -> Result<String, ErrorCode> {
        if text.len() > MAX_FIXTURE_TEXT_BYTES {
            return Err(ErrorCode::InvalidFrame);
        }
        self.publish(|id, event_id| encode_event(id, event_id, text))
    }

    /// One ordered observation notification. Validate even without subscribers.
    pub fn publish_peer(&mut self, change: &PeerChange) -> Result<String, ErrorCode> {
        if !valid_key(&change.key) {
            return Err(ErrorCode::InvalidFrame);
        }
        self.publish(|id, event_id| encode_peer_event(id, event_id, change))
    }

    fn publish(
        &mut self,
        encode: impl Fn(&str, &str) -> Result<Vec<u8>, ProtocolError>,
    ) -> Result<String, ErrorCode> {
        let next = self
            .last_event
            .checked_add(1)
            .ok_or(ErrorCode::ResourceLimit)?;
        let event_id = format!("e-{next}");
        // Stage at most MAX_SUBSCRIPTIONS frames before changing any queue:
        // invalid input cannot partially publish to only some subscribers.
        let frames: Result<Vec<_>, _> = self
            .subscriptions
            .iter()
            .map(|(id, queue)| {
                if queue.overflow {
                    Ok(None)
                } else {
                    encode(&id.wire_id(), &event_id).map(Some)
                }
            })
            .collect();
        let frames = frames.map_err(|_| ErrorCode::InvalidFrame)?;
        self.last_event = next;
        for (queue, payload) in self.subscriptions.values_mut().zip(frames) {
            if let Some(payload) = payload {
                queue.push(payload);
            }
        }
        Ok(event_id)
    }

    /// Pop one encoded payload. Transport must not accumulate popped frames:
    /// at most one additional in-flight frame per connection.
    pub fn pop(&mut self, id: SubscriptionId) -> Result<Option<Vec<u8>>, ErrorCode> {
        self.subscriptions
            .get_mut(&id)
            .ok_or(ErrorCode::Internal)?
            .pop()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::subscription::decode_event;

    fn next(hub: &mut Hub, id: SubscriptionId) -> String {
        let payload = hub.pop(id).unwrap().unwrap();
        decode_event(&payload, &id.wire_id()).unwrap().event_id
    }

    #[test]
    fn independent_fifo_and_no_history() {
        let mut hub = Hub::default();
        assert_eq!(hub.publish_fixture("old").unwrap(), "e-1");
        let a = hub.subscribe().unwrap();
        assert_eq!(hub.pop(a), Ok(None));
        let first = hub.publish_fixture("first").unwrap();
        let b = hub.subscribe().unwrap();
        let second = hub.publish_fixture("second").unwrap();
        assert_eq!(next(&mut hub, a), first);
        assert_eq!(next(&mut hub, a), second);
        assert_eq!(next(&mut hub, b), second);
        assert_eq!(hub.pop(a), Ok(None));
        assert_eq!(hub.pop(b), Ok(None));
        assert!(hub.unsubscribe(a));
        assert!(!hub.unsubscribe(a));
        assert_eq!(hub.pop(a), Err(ErrorCode::Internal));
        let c = hub.subscribe().unwrap();
        assert_ne!(a, c);
        assert_eq!(hub.pop(c), Ok(None));
    }

    #[test]
    fn slow_subscriber_overflow_does_not_block_fast_subscriber() {
        let mut hub = Hub::default();
        let slow = hub.subscribe().unwrap();
        let fast = hub.subscribe().unwrap();
        for _ in 0..MAX_QUEUED_EVENTS {
            let published = hub.publish_fixture("fixture").unwrap();
            assert_eq!(next(&mut hub, fast), published);
        }
        assert_eq!(hub.subscriptions[&slow].frames.len(), MAX_QUEUED_EVENTS);
        let published = hub.publish_fixture("overflow").unwrap();
        assert_eq!(next(&mut hub, fast), published);
        assert_eq!(hub.pop(slow), Err(ErrorCode::SubscriptionOverflow));
        assert_eq!(hub.subscriptions[&slow].bytes, 0);
        assert!(hub.subscriptions[&slow].frames.is_empty());
        let published = hub.publish_fixture("after").unwrap();
        assert_eq!(next(&mut hub, fast), published);
        assert_eq!(hub.pop(slow), Err(ErrorCode::SubscriptionOverflow));
        assert!(hub.unsubscribe(slow));
        let recovered = hub.subscribe().unwrap();
        assert_eq!(hub.pop(recovered), Ok(None));
    }

    #[test]
    fn byte_limit_includes_headers_and_releases_on_pop() {
        let mut hub = Hub::default();
        let id = hub.subscribe().unwrap();
        let large = "\u{0000}".repeat(MAX_FIXTURE_TEXT_BYTES);
        let mut count = 0;
        while !hub.subscriptions[&id].overflow {
            hub.publish_fixture(&large).unwrap();
            count += 1;
            assert!(count < MAX_QUEUED_EVENTS);
        }
        assert_eq!(hub.pop(id), Err(ErrorCode::SubscriptionOverflow));
        let fresh = hub.subscribe().unwrap();
        hub.publish_fixture(&large).unwrap();
        let expected = hub.subscriptions[&fresh].bytes;
        let payload = hub.pop(fresh).unwrap().unwrap();
        assert_eq!(expected, payload.len() + FRAME_HEADER_BYTES);
        assert_eq!(hub.subscriptions[&fresh].bytes, 0);
        // Exact byte boundary, followed by one more framed byte.
        let mut queue = Queue::default();
        let size = MAX_QUEUED_BYTES / 32;
        for _ in 0..32 {
            queue.push(vec![0; size - FRAME_HEADER_BYTES]);
        }
        assert_eq!(queue.bytes, MAX_QUEUED_BYTES);
        assert!(!queue.overflow);
        queue.push(vec![0]);
        assert_eq!(queue.pop(), Err(ErrorCode::SubscriptionOverflow));
    }

    #[test]
    fn capacity_and_invalid_input_do_not_mutate_state() {
        let mut hub = Hub::default();
        let ids: Vec<_> = (0..MAX_SUBSCRIPTIONS)
            .map(|_| hub.subscribe().unwrap())
            .collect();
        assert_eq!(hub.subscribe(), Err(ErrorCode::ResourceLimit));
        assert_eq!(
            hub.publish_fixture(&"x".repeat(MAX_FIXTURE_TEXT_BYTES + 1)),
            Err(ErrorCode::InvalidFrame)
        );
        assert_eq!(hub.pop(ids[0]), Ok(None));
        assert_eq!(hub.publish_fixture("valid").unwrap(), "e-1");
        assert!(hub.unsubscribe(ids[0]));
        assert_ne!(hub.subscribe().unwrap(), ids[0]);
    }

    #[test]
    fn peer_notifications_follow_table_order_and_new_subscriber_has_no_history() {
        use crate::ipc::peer_events::decode_peer_event;
        use crate::peer_snapshot::SnapshotSequence;
        use crate::peer_table::{ChangeKind, PeerPolicy, PeerState, PeerTable};
        use std::net::{Ipv4Addr, SocketAddrV4};
        use std::time::Duration;

        let mut table = PeerTable::new(PeerPolicy::default()).unwrap();
        let endpoint = SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 2425);
        let mut hub = Hub::default();
        let early = hub.subscribe().unwrap();
        let first = table
            .observe(Duration::ZERO, 1, endpoint, b"1:1:user:host:1:")
            .unwrap();
        assert_eq!(first.changes.len(), 1);
        assert_eq!(hub.publish_peer(&first.changes[0]).unwrap(), "e-1");
        let late = hub.subscribe().unwrap();
        assert_eq!(hub.pop(late), Ok(None));
        let changes = table
            .observe(Duration::from_secs(60), 1, endpoint, b"1:2:user:host:1:")
            .unwrap()
            .changes;
        assert_eq!(
            changes.iter().map(|change| change.kind).collect::<Vec<_>>(),
            vec![ChangeKind::Stale, ChangeKind::Reappeared]
        );
        for change in &changes {
            hub.publish_peer(change).unwrap();
        }
        let initial = hub.pop(early).unwrap().unwrap();
        assert_eq!(
            decode_peer_event(&initial, &early.wire_id())
                .unwrap()
                .change,
            first.changes[0]
        );
        for change in &changes {
            for id in [early, late] {
                let payload = hub.pop(id).unwrap().unwrap();
                assert_eq!(
                    decode_peer_event(&payload, &id.wire_id()).unwrap().change,
                    *change
                );
            }
        }
        assert_eq!(hub.pop(late), Ok(None));
        let view = SnapshotSequence::default().capture(&table).unwrap();
        assert_eq!(view.rows()[0].peer.state, PeerState::Online);
        assert_eq!(view.rows()[0].key, changes[1].key);
        // Refresh changes current row timing but is not a semantic notification.
        let refresh = table
            .observe(Duration::from_secs(61), 1, endpoint, b"1:3:user:host:1:")
            .unwrap();
        assert!(refresh.changes.is_empty());
        for change in table.forget_all() {
            assert_eq!(change.kind, ChangeKind::Forgotten);
            hub.publish_peer(&change).unwrap();
        }
        let payload = hub.pop(late).unwrap().unwrap();
        assert_eq!(
            decode_peer_event(&payload, &late.wire_id())
                .unwrap()
                .change
                .kind,
            ChangeKind::Forgotten
        );
        assert!(table.peers().is_empty());
    }

    #[test]
    fn peer_fanout_shares_sequence_and_overflow_budget_with_fixture_events() {
        use crate::ipc::peer_events::decode_peer_event;
        use crate::peer_table::{ChangeKind, PeerKey};
        use std::net::{Ipv4Addr, SocketAddrV4};

        let mut hub = Hub::default();
        let mut change = PeerChange {
            kind: ChangeKind::Discovered,
            key: PeerKey {
                interface_scope: 1,
                endpoint: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 2425),
                sender_name: vec![b'a'; 255],
                sender_host: Vec::new(),
            },
        };
        assert_eq!(hub.publish_peer(&change), Err(ErrorCode::InvalidFrame));
        change.key.sender_host = vec![b'b'; 255];
        let slow = hub.subscribe().unwrap();
        let fast = hub.subscribe().unwrap();
        assert_eq!(hub.publish_fixture("fixture").unwrap(), "e-1");
        assert_eq!(next(&mut hub, fast), "e-1");
        for _ in 1..=MAX_QUEUED_EVENTS {
            let event_id = hub.publish_peer(&change).unwrap();
            let payload = hub.pop(fast).unwrap().unwrap();
            assert_eq!(
                decode_peer_event(&payload, &fast.wire_id())
                    .unwrap()
                    .event_id,
                event_id
            );
        }
        assert_eq!(hub.pop(slow), Err(ErrorCode::SubscriptionOverflow));
        assert_eq!(hub.pop(fast), Ok(None));
        assert!(hub.unsubscribe(slow));
        let new = hub.subscribe().unwrap();
        assert_eq!(hub.pop(new), Ok(None));
        assert!(hub.publish_peer(&change).is_ok());
        assert!(hub.pop(new).unwrap().is_some());
    }
}
