//! Daemon-owned text delivery. No adapter selection or implicit startup.
//! Only the owner and its private synchronous Network callback share state.
//! Never call Network while holding the delivery guard.
use lanlink_core::ipc::ErrorCode;
use lanlink_core::ipc::text::events::{TextEventData, TextReceivedEvent, TextSendStatusEvent};
use lanlink_core::ipc::text::{TextAvailability, TextSendRequest};
use lanlink_core::peer_table::{PeerChange, PeerKey, PeerTable};
use lanlink_core::subscriptions::{Hub, TextSubscriptionId};
use lanlink_core::text_receive::ReceivedText;
use lanlink_core::text_send::MessageId;
use lanlink_network::discovery_session::{
    DiscoverySession, MAX_TEXT_CONSUME_BATCH, TextBatch, TextConsumer, TextQueueError,
    TextQueueRequest,
};
use std::io;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

pub(crate) mod connection;
pub(crate) mod service;
pub use service::TextService;

struct Frame {
    id: TextSubscriptionId,
    bytes: Vec<u8>,
    used: usize,
}

struct FirstSubscription {
    id: TextSubscriptionId,
    replied: bool,
}

pub(crate) struct State {
    ready: Option<u64>,
    first: Option<FirstSubscription>,
    hub: Hub,
    availability: TextAvailability,
    // At most one extra frame per registered text connection.
    writing: Vec<Frame>,
}

impl State {
    fn pending(mut hub: Hub) -> Self {
        hub.invalidate_text_subscriptions();
        Self {
            ready: None,
            first: None,
            hub,
            availability: TextAvailability::Pending,
            writing: Vec::new(),
        }
    }

    fn candidate(&self) -> Result<u64, ErrorCode> {
        if self.availability != TextAvailability::Pending || self.first.is_some() {
            return Err(ErrorCode::AccessDenied);
        }
        self.ready.ok_or(ErrorCode::AccessDenied)
    }

    fn reserve(&mut self, requested: u64) -> Result<TextSubscriptionId, ErrorCode> {
        let epoch = match self.availability {
            TextAvailability::Pending => self.candidate()?,
            TextAvailability::Active(epoch) if self.live(epoch) => epoch,
            _ => return Err(ErrorCode::AccessDenied),
        };
        if requested != epoch {
            return Err(ErrorCode::AccessDenied);
        }
        let id = self.hub.reserve_text(epoch)?;
        if self.availability == TextAvailability::Pending {
            self.first = Some(FirstSubscription { id, replied: false });
        }
        Ok(id)
    }

    fn confirm(&mut self, id: TextSubscriptionId) -> Result<(), ErrorCode> {
        if !self.hub.is_text_reserved(id) {
            return Err(ErrorCode::AccessDenied);
        }
        if let Some(first) = &mut self.first {
            if first.id != id || first.replied {
                return Err(ErrorCode::AccessDenied);
            }
            first.replied = true;
            return Ok(());
        }
        if !self.live(id.session()) {
            return Err(ErrorCode::AccessDenied);
        }
        self.hub.confirm_text(id)
    }

    // A completed local reply alone cannot activate a candidate. Recheck on
    // the next successful Network poll, including its original deadline.
    fn observe_ready(&mut self, ready: Option<u64>) -> io::Result<bool> {
        if self.availability != TextAvailability::Pending {
            return Err(io::Error::other("not a pending candidate"));
        }
        self.ready = ready;
        let Some(first) = &self.first else {
            return Ok(false);
        };
        if ready != Some(first.id.session()) || !self.hub.is_text_reserved(first.id) {
            self.close();
            return Err(io::Error::other("text reservation lost"));
        }
        if !first.replied {
            return Ok(false);
        }
        let id = first.id;
        self.hub
            .confirm_text(id)
            .map_err(|_| io::Error::other("text confirmation failed"))?;
        self.first = None;
        self.ready = None;
        self.availability = TextAvailability::Active(id.session());
        Ok(true)
    }

    fn live(&self, epoch: u64) -> bool {
        self.availability == TextAvailability::Active(epoch)
            && self.hub.has_live_text_subscriber(self.availability)
    }

    fn live_current(&self) -> bool {
        self.hub.has_live_text_subscriber(self.availability)
    }

    fn close(&mut self) {
        self.ready = None;
        self.first = None;
        self.availability = TextAvailability::Closed;
        self.hub.invalidate_text_subscriptions();
        self.writing.clear();
    }

    fn disconnect(&mut self, id: TextSubscriptionId) {
        self.writing.retain(|frame| frame.id != id);
        if self.hub.unsubscribe_text(id) && !self.live_current() {
            self.close();
        }
    }

    fn publish(&mut self, data: TextEventData) -> bool {
        let result = self.hub.publish_text(self.availability, &data);
        self.writing
            .retain(|frame| self.hub.is_live_text_subscription(frame.id));
        if !self.live_current() {
            self.close();
        }
        result.is_ok_and(|outcome| outcome.queued > 0)
    }

    fn complete(&mut self, batch: TextBatch) -> io::Result<()> {
        if !batch.received.is_empty()
            || batch.completed.len() > MAX_TEXT_CONSUME_BATCH
            || batch.completed.iter().any(|(id, status)| {
                !status.is_terminal()
                    || id.sequence == 0
                    || self.availability != TextAvailability::Active(id.session)
            })
        {
            return Err(io::Error::other("invalid direct text batch"));
        }
        for (id, status) in batch.completed {
            if !self.publish(TextEventData::SendStatus(TextSendStatusEvent {
                id,
                status,
            })) {
                return Err(io::Error::other("text terminal publication failed"));
            }
        }
        Ok(())
    }

    fn write(
        &mut self,
        id: TextSubscriptionId,
        send: impl FnOnce(&[u8]) -> io::Result<Option<usize>>,
    ) -> io::Result<()> {
        if self.availability != TextAvailability::Active(id.session())
            || !self.hub.is_live_text_subscription(id)
        {
            return Err(io::Error::other("text subscription ended"));
        }
        let index = match self.writing.iter().position(|frame| frame.id == id) {
            Some(index) => index,
            None => {
                let payload = self
                    .hub
                    .pop_text(id, self.availability)
                    .map_err(|_| io::Error::other("text queue unavailable"))?;
                let Some(payload) = payload else {
                    return Ok(());
                };
                let mut bytes = (payload.len() as u32).to_be_bytes().to_vec();
                bytes.extend_from_slice(&payload);
                self.writing.push(Frame { id, bytes, used: 0 });
                self.writing.len() - 1
            }
        };
        let frame = &mut self.writing[index];
        let remaining = &frame.bytes[frame.used..];
        if let Some(count) = send(remaining)? {
            if count == 0 || count > remaining.len() {
                return Err(io::Error::other("invalid text write progress"));
            }
            frame.used += count;
            if frame.used == frame.bytes.len() {
                self.writing.swap_remove(index);
            }
        }
        Ok(())
    }
}

struct Consumer(Arc<Mutex<State>>);

impl TextConsumer for Consumer {
    fn is_live(&self, epoch: u64) -> bool {
        self.0.try_lock().is_ok_and(|state| state.live(epoch))
    }

    fn accept(&mut self, epoch: u64, item: ReceivedText) -> bool {
        let Ok(mut state) = self.0.try_lock() else {
            return false;
        };
        if !state.live(epoch) {
            return false;
        }
        let published = state.publish(TextEventData::Received(TextReceivedEvent {
            session: epoch,
            encoding: item.encoding(),
            request_ack: item.request_ack(),
            peer: item.peer,
            packet_number: item.packet_number,
            body: item.body,
        }));
        #[cfg(lanlink_ci_poll_ms = "activity")]
        if published {
            crate::activity::ACTIVITY.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        published
    }

    fn revoke_peer(&mut self, _: u64, _: &PeerKey) {
        // Encoded queues cannot selectively recall one peer. End this epoch.
        self.close();
    }

    fn close(&mut self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).close();
    }
}

/// A single explicitly prepared candidate with the daemon's existing Hub.
/// Only the local owner may supply the pending Network source. IPC callers
/// cannot create candidates or pick the persistent epoch.
pub struct TextOwner {
    source: DiscoverySession,
    state: Arc<Mutex<State>>,
}

impl TextOwner {
    pub fn pending(source: DiscoverySession, hub: Hub) -> io::Result<Self> {
        if !source.has_pending_text() {
            return Err(io::Error::other("expected pending text source"));
        }
        Ok(Self {
            source,
            state: Arc::new(Mutex::new(State::pending(hub))),
        })
    }

    /// Give the daemon's ordinary control path a scoped borrow of the same
    /// Hub. Do not call Network or perform blocking I/O from this callback.
    fn with_hub<T>(&mut self, f: impl FnOnce(&mut Hub) -> T) -> io::Result<T> {
        let mut state = self.state()?;
        Ok(f(&mut state.hub))
    }

    fn state(&self) -> io::Result<MutexGuard<'_, State>> {
        self.state
            .try_lock()
            .map_err(|_| io::Error::other("text owner unavailable"))
    }

    pub fn peers(&self) -> Option<&PeerTable> {
        self.source.peers()
    }

    pub fn availability(&self) -> TextAvailability {
        self.state()
            .map_or(TextAvailability::Closed, |state| state.availability)
    }

    /// Read cached readiness only. No poll, authorization or clock extension.
    pub fn candidate(&self) -> Result<u64, ErrorCode> {
        self.state().map_err(|_| ErrorCode::Internal)?.candidate()
    }

    /// Only for an authenticated connection requesting an explicit text stream.
    pub fn reserve(&mut self, epoch: u64) -> Result<TextSubscriptionId, ErrorCode> {
        self.state()
            .map_err(|_| ErrorCode::Internal)?
            .reserve(epoch)
    }

    /// Call exactly once after the complete subscription response was written
    /// within the frame deadline. On disconnect or write failure cancel instead.
    pub fn confirm(&mut self, id: TextSubscriptionId) -> Result<(), ErrorCode> {
        self.state().map_err(|_| ErrorCode::Internal)?.confirm(id)
    }

    pub fn disconnect(&mut self, id: TextSubscriptionId) -> io::Result<()> {
        self.state()?.disconnect(id);
        Ok(())
    }

    /// Single nonblocking write attempt. None means would-block. The transport
    /// must close on error and enforce the absolute deadline across attempts.
    pub fn poll_write(
        &mut self,
        id: TextSubscriptionId,
        send: impl FnOnce(&[u8]) -> io::Result<Option<usize>>,
    ) -> io::Result<()> {
        let mut state = self.state()?;
        let result = state.write(id, send);
        if result.is_err() {
            state.disconnect(id);
        }
        result
    }

    /// Caller has authorized this local connection. Network refreshes the
    /// exact remote grant and consumer before spending a persistent number.
    pub fn queue(
        &mut self,
        now: Duration,
        request: &TextSendRequest,
    ) -> Result<MessageId, ErrorCode> {
        if !self.state().is_ok_and(|state| state.live(request.session)) {
            return Err(ErrorCode::AccessDenied);
        }
        let queued = self
            .source
            .queue_text(
                now,
                TextQueueRequest {
                    session: request.session,
                    peer: &request.peer,
                    encoding: request.encoding,
                    body: &request.body,
                    request_ack: request.request_ack,
                },
            )
            .map_err(queue_error);
        #[cfg(lanlink_ci_poll_ms = "activity")]
        if queued.is_ok() {
            crate::activity::ACTIVITY.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        queued
    }

    pub fn poll(&mut self, now: Duration) -> io::Result<Vec<PeerChange>> {
        let result = self.poll_inner(now);
        if result.is_err() {
            self.abort();
        }
        result
    }

    fn poll_inner(&mut self, now: Duration) -> io::Result<Vec<PeerChange>> {
        if self.availability() == TextAvailability::Pending {
            let changes = self.source.poll(now)?;
            let ready = self.source.ready_text_epoch()?;
            let activate = self.state()?.observe_ready(ready)?;
            if activate {
                let consumer = Consumer(Arc::clone(&self.state));
                self.source.activate_text_direct(Box::new(consumer))?;
            }
            return Ok(changes);
        }
        if !self.state()?.live_current() {
            return Err(io::Error::other("no active text consumer"));
        }
        let changes = self.source.poll(now)?;
        let batch = self
            .source
            .take_text_batch()
            .ok_or_else(|| io::Error::other("missing text batch"))?;
        let mut state = self.state()?;
        if !state.live_current() {
            return Err(io::Error::other("text consumer lost"));
        }
        state.complete(batch)?;
        Ok(changes)
    }

    pub fn stop(&mut self, now: Duration) -> io::Result<()> {
        let result = self.source.stop(now).map(|_| ());
        self.state()?.close();
        result
    }

    pub fn abort(&mut self) {
        self.source.abort();
        if let Ok(mut state) = self.state() {
            state.close();
        }
    }
}

fn queue_error(error: TextQueueError) -> ErrorCode {
    match error {
        TextQueueError::Inactive
        | TextQueueError::SessionMismatch
        | TextQueueError::Unauthorized => ErrorCode::AccessDenied,
        TextQueueError::Capacity => ErrorCode::ResourceLimit,
        TextQueueError::InvalidDraft => ErrorCode::InvalidFrame,
        TextQueueError::SessionFault => ErrorCode::Internal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lanlink_core::discovery_policy::Ingress;
    use lanlink_core::ipc::text::events::decode_text_event;
    use lanlink_core::subscriptions::{MAX_QUEUED_EVENTS, MAX_SUBSCRIPTIONS};
    use lanlink_core::text_receive::{ReceivePolicy, TextInbox};
    use lanlink_core::text_send::SendStatus;
    use std::net::{Ipv4Addr, SocketAddrV4};

    fn peer() -> PeerKey {
        PeerKey {
            interface_scope: 1,
            endpoint: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 2425),
            sender_name: b"user".to_vec(),
            sender_host: b"host".to_vec(),
        }
    }

    fn setup() -> (Consumer, TextSubscriptionId) {
        let mut hub = Hub::default();
        let availability = TextAvailability::Active(7);
        let id = hub.subscribe_text(7, availability).unwrap();
        let state = State {
            ready: None,
            first: None,
            hub,
            availability,
            writing: Vec::new(),
        };
        (Consumer(Arc::new(Mutex::new(state))), id)
    }

    fn receive(consumer: &mut Consumer, epoch: u64) -> bool {
        let peer = peer();
        let ingress = Ingress {
            interface_index: peer.interface_scope,
            source: peer.endpoint,
            destination: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 2), 2425),
        };
        let mut inbox = TextInbox::new_direct(ReceivePolicy::default()).unwrap();
        inbox
            .receive_to(
                Duration::ZERO,
                ingress,
                Some(&peer),
                b"1:7:user:host:288:hello\0",
                consumer.is_live(epoch),
                |item| consumer.accept(epoch, item),
            )
            .unwrap()
            .ack
            .is_some()
    }

    fn batch(sequence: u64) -> TextBatch {
        TextBatch {
            received: Vec::new(),
            completed: vec![(
                MessageId {
                    session: 7,
                    sequence,
                },
                SendStatus::AckMatched,
            )],
        }
    }

    fn read(state: &mut State, id: TextSubscriptionId) -> TextEventData {
        let mut frame = Vec::new();
        state
            .write(id, |bytes| {
                frame.extend_from_slice(bytes);
                Ok(Some(bytes.len()))
            })
            .unwrap();
        let length = u32::from_be_bytes(frame[..4].try_into().unwrap());
        assert_eq!(length as usize, frame.len() - 4);
        decode_text_event(&frame[4..], &id.wire_id(), 7)
            .unwrap()
            .data
    }

    #[test]
    fn text_delivery_shares_capacity_and_orders_typed_events_without_ordinary_leak() {
        let (mut consumer, id) = setup();
        let ordinary = consumer.0.lock().unwrap().hub.subscribe().unwrap();
        assert!(!receive(&mut consumer, 8));
        assert!(receive(&mut consumer, 7));
        let mut state = consumer.0.lock().unwrap();
        state.complete(batch(5)).unwrap();
        let TextEventData::Received(item) = read(&mut state, id) else {
            panic!("expected received event");
        };
        assert_eq!(item.peer, peer());
        assert_eq!(item.body, "hello");
        assert_eq!(item.packet_number, 7);
        assert!(item.request_ack);
        let TextEventData::SendStatus(event) = read(&mut state, id) else {
            panic!("expected terminal event");
        };
        assert_eq!(event.id.sequence, 5);
        assert_eq!(event.status, SendStatus::AckMatched);
        assert!(state.hub.pop(ordinary).unwrap().is_none());
        for _ in 2..MAX_SUBSCRIPTIONS {
            state.hub.subscribe().unwrap();
        }
        assert_eq!(state.hub.subscribe(), Err(ErrorCode::ResourceLimit));
    }

    #[test]
    fn text_delivery_partial_write_resumes_at_exact_offset_without_second_pop() {
        let (consumer, id) = setup();
        let mut state = consumer.0.lock().unwrap();
        state.complete(batch(1)).unwrap();
        state.complete(batch(2)).unwrap();
        let mut frame = Vec::new();
        state
            .write(id, |bytes| {
                frame.extend_from_slice(&bytes[..3]);
                Ok(Some(3))
            })
            .unwrap();
        state.write(id, |_| Ok(None)).unwrap();
        assert_eq!(state.writing.len(), 1);
        state
            .write(id, |bytes| {
                frame.extend_from_slice(bytes);
                Ok(Some(bytes.len()))
            })
            .unwrap();
        assert!(state.writing.is_empty());
        let event = decode_text_event(&frame[4..], &id.wire_id(), 7).unwrap();
        assert!(matches!(event.data, TextEventData::SendStatus(e) if e.id.sequence == 1));
        let next = read(&mut state, id);
        assert!(matches!(next, TextEventData::SendStatus(e) if e.id.sequence == 2));
    }

    #[test]
    fn text_delivery_revoke_cancels_all_text_frames_and_preserves_ordinary() {
        let (mut consumer, id) = setup();
        let (other, ordinary) = {
            let mut state = consumer.0.lock().unwrap();
            let other = state
                .hub
                .subscribe_text(7, TextAvailability::Active(7))
                .unwrap();
            let ordinary = state.hub.subscribe().unwrap();
            state.complete(batch(1)).unwrap();
            state.write(id, |_| Ok(Some(1))).unwrap();
            state.complete(batch(2)).unwrap();
            (other, ordinary)
        };
        consumer.revoke_peer(7, &peer());
        consumer.close();
        assert!(!receive(&mut consumer, 7));
        let mut state = consumer.0.lock().unwrap();
        assert!(state.writing.is_empty());
        assert!(state.hub.is_subscribed(ordinary));
        for token in [id, other] {
            assert!(!state.hub.is_text_subscribed(token));
            assert!(state.write(token, |_| panic!("revoked")).is_err());
        }
    }

    #[test]
    fn text_delivery_overflow_cancels_only_slow_writer_and_fast_consumer_can_ack() {
        let (mut consumer, slow) = setup();
        let fast = {
            let mut state = consumer.0.lock().unwrap();
            state.complete(batch(1)).unwrap();
            state.write(slow, |_| Ok(None)).unwrap();
            for sequence in 2..=MAX_QUEUED_EVENTS + 1 {
                state.complete(batch(sequence as u64)).unwrap();
            }
            state
                .hub
                .subscribe_text(7, TextAvailability::Active(7))
                .unwrap()
        };
        assert!(receive(&mut consumer, 7));
        let mut state = consumer.0.lock().unwrap();
        assert!(state.writing.is_empty());
        assert!(state.write(slow, |_| panic!("overflow")).is_err());
        assert!(matches!(read(&mut state, fast), TextEventData::Received(_)));
        state.disconnect(slow);
        assert!(state.live(7));
        state.disconnect(fast);
        assert_eq!(state.availability, TextAvailability::Closed);
    }

    #[test]
    fn text_delivery_last_overflow_refuses_ack_and_closes_epoch() {
        let (mut consumer, id) = setup();
        {
            let mut state = consumer.0.lock().unwrap();
            for sequence in 1..=MAX_QUEUED_EVENTS {
                state.complete(batch(sequence as u64)).unwrap();
            }
        }
        assert!(!receive(&mut consumer, 7));
        let state = consumer.0.lock().unwrap();
        assert_eq!(state.availability, TextAvailability::Closed);
        assert!(!state.hub.is_text_subscribed(id));
    }

    #[test]
    fn text_delivery_rejects_invalid_batches_before_first_publication() {
        let (consumer, id) = setup();
        let mut state = consumer.0.lock().unwrap();
        for (session, sequence, status) in [
            (8, 1, SendStatus::AckMatched),
            (7, 0, SendStatus::OutcomeUnknown),
            (7, 2, SendStatus::WaitingForAck),
        ] {
            let mut invalid = batch(1);
            invalid
                .completed
                .push((MessageId { session, sequence }, status));
            assert!(state.complete(invalid).is_err());
        }
        let mut oversized = batch(1);
        let entry = oversized.completed[0];
        oversized
            .completed
            .resize(MAX_TEXT_CONSUME_BATCH + 1, entry);
        assert!(state.complete(oversized).is_err());
        state.write(id, |_| panic!("unexpected frame")).unwrap();
    }

    #[test]
    fn text_delivery_maps_queue_rejections_without_claiming_delivery() {
        for reason in [
            TextQueueError::Inactive,
            TextQueueError::SessionMismatch,
            TextQueueError::Unauthorized,
        ] {
            assert_eq!(queue_error(reason), ErrorCode::AccessDenied);
        }
        assert_eq!(
            queue_error(TextQueueError::Capacity),
            ErrorCode::ResourceLimit
        );
        assert_eq!(
            queue_error(TextQueueError::InvalidDraft),
            ErrorCode::InvalidFrame
        );
        assert_eq!(
            queue_error(TextQueueError::SessionFault),
            ErrorCode::Internal
        );
    }

    #[test]
    fn bootstrap_requires_owner_epoch_and_fresh_poll_after_reply() {
        let mut state = State::pending(Hub::default());
        assert_eq!(state.candidate(), Err(ErrorCode::AccessDenied));
        assert_eq!(state.reserve(7), Err(ErrorCode::AccessDenied));
        assert!(!state.observe_ready(Some(7)).unwrap());
        assert_eq!(state.candidate(), Ok(7));
        assert_eq!(state.reserve(8), Err(ErrorCode::AccessDenied));
        let id = state.reserve(7).unwrap();
        assert_eq!(state.reserve(7), Err(ErrorCode::AccessDenied));
        assert_eq!(state.candidate(), Err(ErrorCode::AccessDenied));
        assert!(!state.observe_ready(Some(7)).unwrap());
        assert!(!state.live_current());
        state.confirm(id).unwrap();
        assert_eq!(state.confirm(id), Err(ErrorCode::AccessDenied));
        assert_eq!(state.availability, TextAvailability::Pending);
        assert!(!state.live(7));
        assert!(state.observe_ready(Some(7)).unwrap());
        assert!(state.live(7));
        assert_eq!(state.candidate(), Err(ErrorCode::AccessDenied));
        assert!(state.hub.is_live_text_subscription(id));
    }

    #[test]
    fn bootstrap_lost_readiness_or_epoch_cancels_even_a_completed_reply() {
        for next in [None, Some(8)] {
            let mut hub = Hub::default();
            let ordinary = hub.subscribe().unwrap();
            let mut state = State::pending(hub);
            state.observe_ready(Some(7)).unwrap();
            let id = state.reserve(7).unwrap();
            state.confirm(id).unwrap();
            assert!(state.observe_ready(next).is_err());
            assert_eq!(state.availability, TextAvailability::Closed);
            assert!(!state.hub.is_text_reserved(id));
            assert!(state.hub.is_subscribed(ordinary));
            assert!(state.observe_ready(Some(7)).is_err());
            assert_eq!(state.reserve(7), Err(ErrorCode::AccessDenied));
        }
    }

    #[test]
    fn bootstrap_disconnect_or_capacity_cannot_create_a_live_consumer() {
        use lanlink_core::subscriptions::MAX_SUBSCRIPTIONS;
        let mut hub = Hub::default();
        let first = hub.subscribe().unwrap();
        for _ in 1..MAX_SUBSCRIPTIONS {
            hub.subscribe().unwrap();
        }
        let mut state = State::pending(hub);
        state.observe_ready(Some(7)).unwrap();
        assert_eq!(state.reserve(7), Err(ErrorCode::ResourceLimit));
        assert!(!state.live_current());
        assert!(state.hub.unsubscribe(first));
        let id = state.reserve(7).unwrap();
        state.disconnect(id);
        assert_eq!(state.confirm(id), Err(ErrorCode::AccessDenied));
        assert!(!state.live_current());
        assert_eq!(state.availability, TextAvailability::Closed);
    }

    #[test]
    fn bootstrap_later_reservations_do_not_receive_history_or_keep_epoch_alive() {
        let (consumer, first) = setup();
        let mut state = consumer.0.lock().unwrap();
        let second = state.reserve(7).unwrap();
        state.complete(batch(1)).unwrap();
        state.confirm(second).unwrap();
        state.write(second, |_| panic!("history")).unwrap();
        state.complete(batch(2)).unwrap();
        let event = read(&mut state, second);
        assert!(matches!(event, TextEventData::SendStatus(e) if e.id.sequence == 2));
        let third = state.reserve(7).unwrap();
        state.disconnect(first);
        state.disconnect(second);
        assert_eq!(state.confirm(third), Err(ErrorCode::AccessDenied));
        assert_eq!(state.availability, TextAvailability::Closed);
    }
}
