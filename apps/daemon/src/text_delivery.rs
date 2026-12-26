//! Daemon-owned text delivery. No IPC dispatch, adapter selection or startup.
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

struct Frame {
    id: TextSubscriptionId,
    bytes: Vec<u8>,
    used: usize,
}

struct State {
    hub: Hub,
    availability: TextAvailability,
    // At most one extra frame per registered text connection.
    writing: Vec<Frame>,
}

impl State {
    fn live(&self, epoch: u64) -> bool {
        self.availability == TextAvailability::Active(epoch)
            && self.hub.has_live_text_subscriber(self.availability)
    }

    fn live_current(&self) -> bool {
        self.hub.has_live_text_subscriber(self.availability)
    }

    fn close(&mut self) {
        self.availability = TextAvailability::Closed;
        self.hub.invalidate_text_subscriptions();
        self.writing.clear();
    }

    fn disconnect(&mut self, id: TextSubscriptionId) {
        self.writing.retain(|frame| frame.id != id);
        self.hub.unsubscribe_text(id);
        if !self.live_current() {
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
            if !self.publish(TextEventData::SendStatus(TextSendStatusEvent { id, status })) {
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
        state.publish(TextEventData::Received(TextReceivedEvent {
            session: epoch,
            encoding: item.encoding(),
            request_ack: item.request_ack(),
            peer: item.peer,
            packet_number: item.packet_number,
            body: item.body,
        }))
    }

    fn revoke_peer(&mut self, _: u64, _: &PeerKey) {
        // Encoded queues cannot selectively recall one peer. End this epoch.
        self.close();
    }

    fn close(&mut self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).close();
    }
}

/// A single prepared candidate, with one existing daemon Hub. The caller
/// authenticates connections and provisions the first explicit subscription
/// before activation. No client request may create an owner or choose its epoch.
pub struct TextOwner {
    source: DiscoverySession,
    state: Arc<Mutex<State>>,
}

impl TextOwner {
    pub fn activate(mut source: DiscoverySession, hub: Hub, epoch: u64) -> io::Result<Self> {
        let state = Arc::new(Mutex::new(State {
            hub,
            availability: TextAvailability::Active(epoch),
            writing: Vec::new(),
        }));
        source.activate_text_direct(Box::new(Consumer(Arc::clone(&state))))?;
        Ok(Self { source, state })
    }

    /// Give the daemon's ordinary control path a scoped borrow of the same
    /// Hub. Do not call Network or perform blocking I/O from this callback.
    pub fn with_hub<T>(&mut self, f: impl FnOnce(&mut Hub) -> T) -> io::Result<T> {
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

    pub fn subscribe(&mut self, epoch: u64) -> Result<TextSubscriptionId, ErrorCode> {
        let mut state = self.state().map_err(|_| ErrorCode::Internal)?;
        let availability = state.availability;
        state.hub.subscribe_text(epoch, availability)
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
        self.source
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
            .map_err(queue_error)
    }

    pub fn poll(&mut self, now: Duration) -> io::Result<Vec<PeerChange>> {
        let result = self.poll_inner(now);
        if result.is_err() {
            self.source.abort();
        }
        result
    }

    fn poll_inner(&mut self, now: Duration) -> io::Result<Vec<PeerChange>> {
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
        self.source.stop(now).map(|_| ())
    }

    pub fn abort(&mut self) {
        self.source.abort();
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
