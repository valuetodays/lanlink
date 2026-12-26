//! Single-owner, transport-neutral live fan-out for typed events.
use crate::ipc::peer_events::encode_peer_event;
use crate::ipc::subscription::{MAX_FIXTURE_TEXT_BYTES, encode_event};
use crate::ipc::text::TextAvailability;
use crate::ipc::text::events::{TextEventData, encode_text_event};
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

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum QueueKind {
    #[default]
    Ordinary,
    Reserved(u64),
    Text(u64),
}

#[derive(Default)]
struct Queue {
    kind: QueueKind,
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

/// An explicitly registered text-only subscription, never an ordinary token.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TextSubscriptionId {
    id: SubscriptionId,
    session: u64,
}

impl TextSubscriptionId {
    pub fn wire_id(self) -> String {
        self.id.wire_id()
    }

    pub fn session(self) -> u64 {
        self.session
    }
}

/// Fan-out accounting, not IPC delivery, remote ACK or message persistence.
#[derive(Debug, Eq, PartialEq)]
pub struct PublishOutcome {
    pub event_id: String,
    pub queued: usize,
    pub overflowed: usize,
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
        self.subscribe_kind(QueueKind::Ordinary)
    }

    fn subscribe_kind(&mut self, kind: QueueKind) -> Result<SubscriptionId, ErrorCode> {
        if self.subscriptions.len() >= MAX_SUBSCRIPTIONS {
            return Err(ErrorCode::ResourceLimit);
        }
        self.last_subscription = self
            .last_subscription
            .checked_add(1)
            .ok_or(ErrorCode::ResourceLimit)?;
        let id = SubscriptionId(self.last_subscription);
        self.subscriptions.insert(
            id,
            Queue {
                kind,
                ..Queue::default()
            },
        );
        Ok(id)
    }

    /// The owner must independently authorize the IPC connection and pass its
    /// current availability, never treat a client-supplied epoch as authority.
    /// No new epoch may reuse old text queues: invalidate them first.
    pub fn subscribe_text(
        &mut self,
        requested_session: u64,
        availability: TextAvailability,
    ) -> Result<TextSubscriptionId, ErrorCode> {
        if requested_session == 0 || availability != TextAvailability::Active(requested_session) {
            return Err(ErrorCode::AccessDenied);
        }
        let id = self.reserve_text(requested_session)?;
        self.confirm_text(id)?;
        Ok(id)
    }

    /// Reserve capacity only. The authenticated owner supplies its verified
    /// epoch, never a client-selected grant. No fan-out before confirmation.
    pub fn reserve_text(&mut self, epoch: u64) -> Result<TextSubscriptionId, ErrorCode> {
        if epoch == 0
            || self.subscriptions.values().any(|queue| match queue.kind {
                QueueKind::Text(other) | QueueKind::Reserved(other) => other != epoch,
                QueueKind::Ordinary => false,
            })
        {
            return Err(ErrorCode::AccessDenied);
        }
        let id = self.subscribe_kind(QueueKind::Reserved(epoch))?;
        Ok(TextSubscriptionId { id, session: epoch })
    }

    pub fn is_text_reserved(&self, id: TextSubscriptionId) -> bool {
        self.subscriptions
            .get(&id.id)
            .is_some_and(|queue| queue.kind == QueueKind::Reserved(id.session))
    }

    /// Only after the owner has verified the handshake and current epoch.
    pub fn confirm_text(&mut self, id: TextSubscriptionId) -> Result<(), ErrorCode> {
        let queue = self
            .subscriptions
            .get_mut(&id.id)
            .ok_or(ErrorCode::AccessDenied)?;
        if queue.kind != QueueKind::Reserved(id.session) {
            return Err(ErrorCode::AccessDenied);
        }
        queue.kind = QueueKind::Text(id.session);
        Ok(())
    }

    pub fn unsubscribe(&mut self, id: SubscriptionId) -> bool {
        if !self.is_subscribed(id) {
            return false;
        }
        self.subscriptions.remove(&id).is_some()
    }

    pub fn unsubscribe_text(&mut self, id: TextSubscriptionId) -> bool {
        if !self.is_text_subscribed(id) && !self.is_text_reserved(id) {
            return false;
        }
        self.subscriptions.remove(&id.id).is_some()
    }

    /// Revoke continuity without resetting daemon-local subscription/event IDs.
    /// Session owners must close revoked connections, including in-flight frames.
    pub fn invalidate_subscriptions(&mut self) {
        self.subscriptions.clear();
    }

    /// Discard all text backlog (including overflowed queues); ordinary
    /// subscribers remain unchanged. Caller must close their in-flight frames.
    pub fn invalidate_text_subscriptions(&mut self) {
        self.subscriptions
            .retain(|_, queue| queue.kind == QueueKind::Ordinary);
    }

    pub fn is_subscribed(&self, id: SubscriptionId) -> bool {
        self.subscriptions
            .get(&id)
            .is_some_and(|queue| queue.kind == QueueKind::Ordinary)
    }

    pub fn is_text_subscribed(&self, id: TextSubscriptionId) -> bool {
        self.subscriptions
            .get(&id.id)
            .is_some_and(|queue| queue.kind == QueueKind::Text(id.session))
    }

    /// A popped frame must not continue writing after this particular stream
    /// overflows, even when other consumers of the same epoch remain live.
    pub fn is_live_text_subscription(&self, id: TextSubscriptionId) -> bool {
        self.subscriptions
            .get(&id.id)
            .is_some_and(|queue| queue.kind == QueueKind::Text(id.session) && !queue.overflow)
    }

    /// Current non-overflowed consumers. This does not reserve capacity or
    /// prove that a transport remains connected; owner rechecks on every use.
    pub fn has_live_text_subscriber(&self, availability: TextAvailability) -> bool {
        let TextAvailability::Active(session) = availability else {
            return false;
        };
        session != 0
            && self
                .subscriptions
                .values()
                .any(|queue| queue.kind == QueueKind::Text(session) && !queue.overflow)
    }

    /// Publish to ordinary subscribers present at this call; no replay/history.
    /// Returns the daemon-local event ID even with zero ordinary subscribers.
    pub fn publish_fixture(&mut self, text: &str) -> Result<String, ErrorCode> {
        if text.len() > MAX_FIXTURE_TEXT_BYTES {
            return Err(ErrorCode::InvalidFrame);
        }
        self.publish(QueueKind::Ordinary, |id, event_id| {
            encode_event(id, event_id, text)
        })
        .map(|outcome| outcome.event_id)
    }

    /// One ordered observation notification. Validate even without subscribers.
    pub fn publish_peer(&mut self, change: &PeerChange) -> Result<String, ErrorCode> {
        if !valid_key(&change.key) {
            return Err(ErrorCode::InvalidFrame);
        }
        self.publish(QueueKind::Ordinary, |id, event_id| {
            encode_peer_event(id, event_id, change)
        })
        .map(|outcome| outcome.event_id)
    }

    /// Publish only to live text subscribers bound to the current active epoch.
    /// No consumer means explicit refusal, not successful silent discard.
    /// Even the final live consumer may overflow during this attempt: inspect
    /// the outcome counts and decide how to stop admission in the owner.
    pub fn publish_text(
        &mut self,
        availability: TextAvailability,
        data: &TextEventData,
    ) -> Result<PublishOutcome, ErrorCode> {
        let session = match data {
            TextEventData::Received(received) => received.session,
            TextEventData::SendStatus(status) => status.id.session,
        };
        if session == 0
            || availability != TextAvailability::Active(session)
            || !self.has_live_text_subscriber(availability)
        {
            return Err(ErrorCode::AccessDenied);
        }
        self.publish(QueueKind::Text(session), |id, event_id| {
            encode_text_event(id, event_id, data)
        })
    }

    fn publish(
        &mut self,
        kind: QueueKind,
        encode: impl Fn(&str, &str) -> Result<Vec<u8>, ProtocolError>,
    ) -> Result<PublishOutcome, ErrorCode> {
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
                if queue.kind != kind || queue.overflow {
                    Ok(None)
                } else {
                    encode(&id.wire_id(), &event_id).map(Some)
                }
            })
            .collect();
        let frames = frames.map_err(|_| ErrorCode::InvalidFrame)?;
        self.last_event = next;
        let mut outcome = PublishOutcome {
            event_id,
            queued: 0,
            overflowed: 0,
        };
        for (queue, payload) in self.subscriptions.values_mut().zip(frames) {
            if let Some(payload) = payload {
                queue.push(payload);
                if queue.overflow {
                    outcome.overflowed += 1;
                } else {
                    outcome.queued += 1;
                }
            }
        }
        Ok(outcome)
    }

    /// Pop one ordinary encoded payload. Transport must not accumulate popped
    /// frames: at most one additional in-flight frame per connection.
    pub fn pop(&mut self, id: SubscriptionId) -> Result<Option<Vec<u8>>, ErrorCode> {
        let queue = self.subscriptions.get_mut(&id).ok_or(ErrorCode::Internal)?;
        if queue.kind != QueueKind::Ordinary {
            return Err(ErrorCode::AccessDenied);
        }
        queue.pop()
    }

    /// Recheck the live owner epoch on each pop; a stale connection cannot
    /// read even already queued text. Caller closes on any error or revocation.
    pub fn pop_text(
        &mut self,
        id: TextSubscriptionId,
        availability: TextAvailability,
    ) -> Result<Option<Vec<u8>>, ErrorCode> {
        if availability != TextAvailability::Active(id.session) || !self.is_text_subscribed(id) {
            return Err(ErrorCode::AccessDenied);
        }
        self.subscriptions
            .get_mut(&id.id)
            .ok_or(ErrorCode::AccessDenied)?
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
    fn reserved_text_counts_against_capacity_without_delivery_or_grant() {
        let mut hub = Hub::default();
        let active = TextAvailability::Active(9);
        assert_eq!(hub.reserve_text(0), Err(ErrorCode::AccessDenied));
        let id = hub.reserve_text(9).unwrap();
        assert_eq!(hub.reserve_text(8), Err(ErrorCode::AccessDenied));
        assert!(hub.is_text_reserved(id));
        assert!(!hub.is_text_subscribed(id));
        assert!(!hub.has_live_text_subscriber(active));
        assert_eq!(hub.pop_text(id, active), Err(ErrorCode::AccessDenied));
        for _ in 1..MAX_SUBSCRIPTIONS {
            hub.subscribe().unwrap();
        }
        assert_eq!(hub.subscribe(), Err(ErrorCode::ResourceLimit));
        hub.confirm_text(id).unwrap();
        assert!(hub.is_live_text_subscription(id));
        assert_eq!(hub.confirm_text(id), Err(ErrorCode::AccessDenied));
        assert_eq!(hub.pop_text(id, active), Ok(None));
    }

    #[test]
    fn cancelled_text_reservations_cannot_be_confirmed_or_reused() {
        let mut hub = Hub::default();
        let ordinary = hub.subscribe().unwrap();
        let first = hub.reserve_text(1).unwrap();
        assert!(hub.unsubscribe_text(first));
        let second = hub.reserve_text(2).unwrap();
        assert_ne!(first.wire_id(), second.wire_id());
        assert_eq!(hub.confirm_text(first), Err(ErrorCode::AccessDenied));
        hub.invalidate_text_subscriptions();
        assert_eq!(hub.confirm_text(second), Err(ErrorCode::AccessDenied));
        assert!(hub.is_subscribed(ordinary));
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

#[cfg(test)]
mod text_tests;
