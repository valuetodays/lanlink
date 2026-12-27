//! Explicit single-interface discovery candidate. No background worker,
//! automatic selection, Daemon integration, or LAN activation at startup.

use lanlink_core::discovery_policy::{
    AuthorizedInterfaces, DiscoveryAction, DiscoveryScheduler, Ingress, IngressOutcome,
    InterfaceAddress, InterfaceSelection,
};
use lanlink_core::ipmsg_discovery::{DiscoveryEnvelope, DiscoveryMode};
use lanlink_core::ipmsg_text::{TextEncoding, TextEnvelope, TextPayload};
use lanlink_core::packet_journal::PersistentPacketNumbers;
use lanlink_core::packet_numbers::DiscoveryNumbers;
#[cfg(test)]
use lanlink_core::packet_numbers::SharedPacketNumbers;
use lanlink_core::peer_table::{PeerChange, PeerKey, PeerPolicy, PeerTable};
use lanlink_core::text_policy::{Admission, TextPolicy};
use lanlink_core::text_receive::{ReceiveDisposition, ReceivePolicy, ReceivedText, TextInbox};
use lanlink_core::text_send::{
    LocalSendResult, MessageId, SendError, SendState, SendStatus, TextDraft,
};
use std::io;
use std::net::SocketAddrV4;
use std::time::Duration;

#[cfg(target_os = "linux")]
use crate::linux_udp::LinuxScopedUdp as NativeUdp;
#[cfg(target_os = "windows")]
use crate::windows_udp::WindowsScopedUdp as NativeUdp;

/// Maximum native receive attempts per poll, including malformed packets.
pub const MAX_RECEIVE_ATTEMPTS: usize = 32;
const MAX_ACKS_PER_POLL: usize = 8;
/// Maximum entries of each kind transferred to the owner per consumption.
pub const MAX_TEXT_CONSUME_BATCH: usize = 32;
/// Pending candidates have ten seconds from their first poll to activate.
pub const TEXT_CANDIDATE_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_RETRY_CANDIDATES_PER_POLL: usize = 8;

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

// The shared in-memory source is available only to deterministic fixtures.
// Persistent sessions own the locked journal; text activation remains separate.
enum Numbers {
    Legacy(DiscoveryNumbers),
    Persistent(PersistentPacketNumbers),
    #[cfg(test)]
    Shared(SharedPacketNumbers),
}

impl Numbers {
    fn discovery(&mut self) -> io::Result<u64> {
        match self {
            Self::Persistent(numbers) => numbers
                .allocate()
                .map(u64::from)
                .map_err(|_| invalid("persistent packet sequence unavailable")),
            Self::Legacy(numbers) => numbers
                .allocate()
                .map_err(|_| invalid("discovery packet sequence exhausted")),
            #[cfg(test)]
            Self::Shared(numbers) => numbers
                .allocate()
                .map(u64::from)
                .map_err(|_| invalid("discovery packet sequence exhausted")),
        }
    }

    fn text(&mut self) -> io::Result<u32> {
        match self {
            Self::Legacy(_) => Err(invalid("shared number owner required")),
            Self::Persistent(numbers) => numbers
                .allocate()
                .map_err(|_| invalid("persistent packet sequence unavailable")),
            #[cfg(test)]
            Self::Shared(numbers) => numbers
                .allocate()
                .map_err(|_| invalid("shared packet sequence exhausted")),
        }
    }

    fn close(&mut self) {
        match self {
            Self::Legacy(_) => {}
            Self::Persistent(numbers) => numbers.close(),
            #[cfg(test)]
            Self::Shared(numbers) => numbers.close(),
        }
    }
}

struct Identity {
    name: Vec<u8>,
    host: Vec<u8>,
    numbers: Numbers,
}

impl Identity {
    fn new(name: &[u8], host: &[u8], next_packet: u64) -> io::Result<Self> {
        Self::validate(name, host, next_packet)?;
        let numbers = DiscoveryNumbers::new(next_packet)
            .map_err(|_| invalid("discovery packet sequence exhausted"))?;
        Ok(Self {
            name: name.to_vec(),
            host: host.to_vec(),
            numbers: Numbers::Legacy(numbers),
        })
    }

    fn persistent(name: &[u8], host: &[u8], numbers: PersistentPacketNumbers) -> io::Result<Self> {
        Self::validate(name, host, 1)?;
        Ok(Self {
            name: name.to_vec(),
            host: host.to_vec(),
            numbers: Numbers::Persistent(numbers),
        })
    }

    fn validate(name: &[u8], host: &[u8], next_packet: u64) -> io::Result<()> {
        let envelope = DiscoveryEnvelope {
            packet_number: next_packet,
            sender_name: name,
            sender_host: host,
            command: 1,
            extension: b"",
        };
        envelope
            .encode()
            .map(|_| ())
            .map_err(|_| invalid("invalid discovery identity"))
    }

    fn persistent_text_epoch(&self) -> io::Result<u64> {
        let Numbers::Persistent(numbers) = &self.numbers else {
            return Err(invalid("persistent text owner required"));
        };
        let sender_name =
            std::str::from_utf8(&self.name).map_err(|_| invalid("invalid text identity"))?;
        let sender_host =
            std::str::from_utf8(&self.host).map_err(|_| invalid("invalid text identity"))?;
        let encoding = if sender_name.is_ascii() && sender_host.is_ascii() {
            TextEncoding::Ascii
        } else {
            TextEncoding::Utf8
        };
        // Validate without reserving a wire number or emitting a datagram.
        TextEnvelope {
            packet_number: 1,
            sender_name,
            sender_host,
            encoding,
            payload: TextPayload::Ack {
                original_packet_number: 1,
            },
        }
        .encode()
        .map_err(|_| invalid("invalid text identity"))?;
        Ok(numbers.epoch())
    }

    fn encode(&mut self, mode: DiscoveryMode) -> io::Result<Vec<u8>> {
        let number = self.numbers.discovery()?;
        DiscoveryEnvelope {
            packet_number: number,
            sender_name: &self.name,
            sender_host: &self.host,
            command: match mode {
                DiscoveryMode::Entry => 1,
                DiscoveryMode::Exit => 2,
                DiscoveryMode::AnswerEntry => 3,
                DiscoveryMode::Absence => return Err(invalid("unsupported discovery action")),
            },
            extension: b"",
        }
        .encode()
        .map_err(|_| invalid("invalid discovery datagram"))
    }
    fn encode_ack(&mut self, original_packet_number: u32) -> io::Result<Vec<u8>> {
        let packet_number = self.numbers.text()?;
        let sender_name =
            std::str::from_utf8(&self.name).map_err(|_| invalid("invalid text identity"))?;
        let sender_host =
            std::str::from_utf8(&self.host).map_err(|_| invalid("invalid text identity"))?;
        let encoding = if sender_name.is_ascii() && sender_host.is_ascii() {
            TextEncoding::Ascii
        } else {
            TextEncoding::Utf8
        };
        TextEnvelope {
            packet_number,
            sender_name,
            sender_host,
            encoding,
            payload: TextPayload::Ack {
                original_packet_number,
            },
        }
        .encode()
        .map_err(|_| invalid("invalid ACK datagram"))
    }
}

type Packet = (Ingress, Vec<u8>);

trait Transport {
    fn send(&mut self, action: DiscoveryAction, bytes: &[u8]) -> io::Result<()>;
    fn receive(&mut self) -> io::Result<Option<Packet>>;
    fn text_snapshot(&mut self) -> io::Result<Vec<InterfaceAddress>>;
    fn preflight_text(
        &mut self,
        selection: InterfaceSelection,
        destination: SocketAddrV4,
    ) -> io::Result<()>;
    fn send_text(
        &mut self,
        selection: InterfaceSelection,
        destination: SocketAddrV4,
        bytes: &[u8],
    ) -> io::Result<()>;
    fn is_revoked(&self) -> bool;
    fn revoke(&mut self);
}

impl Transport for NativeUdp {
    fn send(&mut self, action: DiscoveryAction, bytes: &[u8]) -> io::Result<()> {
        NativeUdp::send(self, action, bytes)
    }

    fn receive(&mut self) -> io::Result<Option<Packet>> {
        self.try_receive()
            .map(|packet| packet.map(|packet| (packet.ingress, packet.bytes)))
    }

    fn text_snapshot(&mut self) -> io::Result<Vec<InterfaceAddress>> {
        Ok(crate::snapshot()?
            .into_iter()
            .map(|row| row.interface)
            .collect())
    }

    fn preflight_text(
        &mut self,
        selection: InterfaceSelection,
        destination: SocketAddrV4,
    ) -> io::Result<()> {
        NativeUdp::preflight_text(self, selection, destination)
    }

    fn send_text(
        &mut self,
        selection: InterfaceSelection,
        destination: SocketAddrV4,
        bytes: &[u8],
    ) -> io::Result<()> {
        NativeUdp::send_text(self, selection, destination, bytes)
    }

    fn is_revoked(&self) -> bool {
        NativeUdp::is_revoked(self)
    }

    fn revoke(&mut self) {
        NativeUdp::revoke(self);
    }
}

// A validated candidate is not a grant. It is consumed at most once,
// after a successful discovery poll and fresh scope validation.
struct PendingText {
    selection: InterfaceSelection,
    scope: AuthorizedInterfaces,
    allowlist: Vec<PeerKey>,
    epoch: u64,
    first_poll: Option<Duration>,
}

impl PendingText {
    fn new(
        identity: &Identity,
        selection: InterfaceSelection,
        snapshot: &[InterfaceAddress],
        allowlist: &[PeerKey],
    ) -> io::Result<Self> {
        let epoch = identity.persistent_text_epoch()?;
        let scope = TextPolicy::validate_allowlist(snapshot, selection, allowlist)
            .map_err(|_| invalid("invalid text candidate allowlist"))?;
        Ok(Self {
            selection,
            scope,
            allowlist: allowlist.to_vec(),
            epoch,
            first_poll: None,
        })
    }
}

/// Process-local results, not a durable message history or delivery receipt.
/// No Debug implementation: received entries carry private text.
pub struct TextBatch {
    pub received: Vec<ReceivedText>,
    pub completed: Vec<(MessageId, SendStatus)>,
}

/// Explicit application draft for the current owner. No Debug: private text.
pub struct TextQueueRequest<'a> {
    pub session: u64,
    pub peer: &'a PeerKey,
    pub encoding: TextEncoding,
    pub body: &'a str,
    pub request_ack: bool,
}

/// Queue rejection is distinct from the eventual terminal send status.
/// SessionFault means the owner was permanently closed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextQueueError {
    Inactive,
    SessionMismatch,
    Unauthorized,
    Capacity,
    InvalidDraft,
    SessionFault,
}

fn queue_error(error: SendError) -> TextQueueError {
    match error {
        SendError::CapacityReached
        | SendError::PeerCapacityReached
        | SendError::SequenceExhausted => TextQueueError::Capacity,
        SendError::InvalidEnvelope(_) | SendError::InvalidPeer => TextQueueError::InvalidDraft,
        _ => TextQueueError::SessionFault,
    }
}

/// One consumer owned by one explicit activation. Calls are synchronous on
/// the session owner: do not block on IPC, re-enter the owner or log payloads.
/// A consumer must check the supplied epoch against its current subscriptions.
pub trait TextConsumer: Send {
    fn is_live(&self, epoch: u64) -> bool;

    /// Return true only after bounded admission to at least one live consumer.
    fn accept(&mut self, epoch: u64, item: ReceivedText) -> bool;

    /// Invalidate queued and in-flight delivery for this peer before returning.
    /// A consumer without per-peer cancellation must invalidate all text streams.
    fn revoke_peer(&mut self, epoch: u64, peer: &PeerKey);

    /// Invalidate this consumer's queues and in-flight delivery, including on
    /// failed activation. Bytes already delivered cannot be recalled.
    fn close(&mut self);
}

struct TextReceiver {
    consumer: Option<Box<dyn TextConsumer>>,
    selection: InterfaceSelection,
    policy: TextPolicy,
    inbox: TextInbox,
    epoch: u64,
    send: SendState,
    retry_cursor: Option<MessageId>,
    retry_first: bool,
    closed_results: Vec<(MessageId, SendStatus)>,
}

struct Session<T: Transport> {
    transport: T,
    scheduler: Option<DiscoveryScheduler>,
    identity: Identity,
    text: Option<TextReceiver>,
    pending_text: Option<PendingText>,
    last_poll: Option<Duration>,
}

impl<T: Transport> Session<T> {
    fn new(transport: T, scope: AuthorizedInterfaces, identity: Identity) -> io::Result<Self> {
        let scheduler = DiscoveryScheduler::new(scope, PeerPolicy::default())
            .map_err(|_| invalid("invalid discovery peer policy"))?;
        Ok(Self {
            transport,
            scheduler: Some(scheduler),
            identity,
            text: None,
            pending_text: None,
            last_poll: None,
        })
    }

    fn scheduler(&mut self) -> io::Result<&mut DiscoveryScheduler> {
        self.scheduler
            .as_mut()
            .ok_or_else(|| invalid("discovery session ended"))
    }

    fn send(&mut self, action: DiscoveryAction) -> io::Result<()> {
        let bytes = self.identity.encode(action.mode)?;
        self.transport.send(action, &bytes)
    }

    fn abort(&mut self) {
        self.transport.revoke();
        self.scheduler = None;
        self.pending_text = None;
        self.last_poll = None;
        if let Some(text) = self.text.as_mut() {
            if let Some(mut consumer) = text.consumer.take() {
                consumer.close();
            }
            text.policy.close();
            text.inbox.close();
            text.retry_cursor = None;
            text.retry_first = false;
            // SendState::close drains at most its existing record capacity.
            // Repeated aborts cannot append a result that was already taken.
            text.closed_results.extend(text.send.close());
        }
        self.identity.numbers.close();
    }

    fn poll(&mut self, now: Duration) -> io::Result<Vec<PeerChange>> {
        let result = self
            .check_pending_deadline(now)
            .and_then(|()| self.poll_inner(now));
        if result.is_err() {
            self.abort();
        } else {
            self.last_poll = Some(now);
        }
        result
    }

    fn check_pending_deadline(&mut self, now: Duration) -> io::Result<()> {
        if let Some(pending) = self.pending_text.as_mut() {
            let first = *pending.first_poll.get_or_insert(now);
            if now
                .checked_sub(first)
                .is_none_or(|elapsed| elapsed >= TEXT_CANDIDATE_TIMEOUT)
            {
                return Err(invalid("text candidate wait expired"));
            }
        }
        Ok(())
    }

    fn pending_text_ready(&mut self) -> io::Result<bool> {
        let result = self.pending_text_ready_inner();
        if result.is_err() {
            self.abort();
        }
        result
    }

    fn ready_text_epoch(&mut self) -> io::Result<Option<u64>> {
        if !self.pending_text_ready()? {
            return Ok(None);
        }
        Ok(self.pending_text.as_ref().map(|pending| pending.epoch))
    }

    fn pending_text_ready_inner(&mut self) -> io::Result<bool> {
        let pending = self
            .pending_text
            .as_ref()
            .ok_or_else(|| invalid("no pending text authorization"))?;
        let Some(now) = self.last_poll else {
            return Ok(false);
        };
        let table = self
            .scheduler
            .as_ref()
            .ok_or_else(|| invalid("discovery session ended"))?
            .peers();
        let snapshot = self.transport.text_snapshot()?;
        let scope =
            TextPolicy::validate_allowlist(&snapshot, pending.selection, &pending.allowlist)
                .map_err(|_| invalid("text candidate scope unavailable"))?;
        if scope != pending.scope || self.identity.persistent_text_epoch()? != pending.epoch {
            return Err(invalid("text candidate scope or epoch changed"));
        }
        Ok(pending
            .allowlist
            .iter()
            .all(|peer| table.is_online_at(peer, now)))
    }

    fn activate_text(&mut self) -> io::Result<()> {
        self.activate_text_with(None)
    }

    fn activate_text_with(
        &mut self,
        mut consumer: Option<Box<dyn TextConsumer>>,
    ) -> io::Result<()> {
        let result = self.activate_text_inner(&mut consumer);
        if result.is_err() {
            if let Some(mut rejected) = consumer {
                rejected.close();
            }
            self.abort();
        }
        result
    }

    fn activate_text_inner(
        &mut self,
        consumer: &mut Option<Box<dyn TextConsumer>>,
    ) -> io::Result<()> {
        let pending = self
            .pending_text
            .take()
            .ok_or_else(|| invalid("no pending text authorization"))?;
        let now = self
            .last_poll
            .ok_or_else(|| invalid("text activation requires discovery poll"))?;
        let table = self
            .scheduler
            .as_ref()
            .ok_or_else(|| invalid("discovery session ended"))?
            .peers();
        let snapshot = self.transport.text_snapshot()?;
        let scope =
            TextPolicy::validate_allowlist(&snapshot, pending.selection, &pending.allowlist)
                .map_err(|_| invalid("text candidate scope unavailable"))?;
        if scope != pending.scope || self.identity.persistent_text_epoch()? != pending.epoch {
            return Err(invalid("text candidate scope or epoch changed"));
        }
        let policy = TextPolicy::new(now, &snapshot, pending.selection, &pending.allowlist, table)
            .map_err(|_| invalid("text candidate not currently authorized"))?;
        let inbox = match consumer.as_ref() {
            Some(sink) => {
                if !sink.is_live(pending.epoch) {
                    return Err(invalid("text consumer unavailable for current epoch"));
                }
                TextInbox::new_direct(ReceivePolicy::default())
            }
            None => TextInbox::new(ReceivePolicy::default()),
        }
        .map_err(|_| invalid("invalid text receive policy"))?;
        let send = SendState::new(pending.epoch).map_err(|_| invalid("invalid text send epoch"))?;
        self.text = Some(TextReceiver {
            consumer: consumer.take(),
            selection: pending.selection,
            policy,
            inbox,
            epoch: pending.epoch,
            send,
            retry_cursor: None,
            retry_first: false,
            closed_results: Vec::new(),
        });
        Ok(())
    }

    fn text_authorized_count(&self) -> Option<usize> {
        self.scheduler.as_ref()?;
        Some(self.text.as_ref()?.policy.authorized_count())
    }

    fn take_text_batch(&mut self) -> Option<TextBatch> {
        self.scheduler.as_ref()?;
        let text = self.text.as_mut()?;
        let received = std::iter::from_fn(|| text.inbox.pop())
            .take(MAX_TEXT_CONSUME_BATCH)
            .collect();
        let completed = text.send.take_terminal(MAX_TEXT_CONSUME_BATCH);
        Some(TextBatch {
            received,
            completed,
        })
    }

    fn take_closed_text_results(&mut self) -> Option<Vec<(MessageId, SendStatus)>> {
        if self.scheduler.is_some() {
            return None;
        }
        let text = self.text.as_mut()?;
        let count = text.closed_results.len().min(MAX_TEXT_CONSUME_BATCH);
        Some(text.closed_results.drain(..count).collect())
    }

    fn refresh_text(&mut self, now: Duration, changes: &[PeerChange]) -> io::Result<()> {
        let Some(text) = self.text.as_mut() else {
            return Ok(());
        };
        let table = self
            .scheduler
            .as_ref()
            .ok_or_else(|| invalid("discovery session ended"))?
            .peers();
        let snapshot = self.transport.text_snapshot()?;
        text.policy
            .refresh(now, &snapshot, table, changes)
            .map_err(|_| invalid("text authorization refresh failed"))?;
        for peer in text.policy.take_revoked() {
            if let Some(consumer) = text.consumer.as_mut() {
                consumer.revoke_peer(text.epoch, &peer);
            }
            text.inbox.revoke_peer(&peer);
            text.send.invalidate_peer(&peer);
        }
        text.inbox
            .advance(now)
            .map_err(|_| invalid("text receive clock"))?;
        text.send
            .advance(now)
            .map_err(|_| invalid("text send clock"))?;
        Ok(())
    }

    fn receive_text(
        &mut self,
        now: Duration,
        ingress: Ingress,
        bytes: &[u8],
        ack_budget: &mut usize,
    ) -> io::Result<()> {
        self.refresh_text(now, &[])?;
        let Some(text) = self.text.as_mut() else {
            return Ok(());
        };
        let table = self
            .scheduler
            .as_ref()
            .ok_or_else(|| invalid("discovery session ended"))?
            .peers();
        let peer = text
            .policy
            .admit_ingress(now, table, ingress, bytes)
            .map_err(|_| invalid("text ingress policy failed"))?;
        let Some(peer) = peer else {
            return Ok(());
        };
        let outcome = match text.consumer.as_mut() {
            Some(consumer) => {
                let epoch = text.epoch;
                let live = consumer.is_live(epoch);
                text.inbox
                    .receive_to(now, ingress, Some(&peer), bytes, live, |item| {
                        consumer.accept(epoch, item)
                    })
            }
            None => text.inbox.receive(now, ingress, Some(&peer), bytes),
        }
        .map_err(|_| invalid("text inbox admission failed"))?;
        if outcome.disposition == ReceiveDisposition::IncomingAck {
            text.send.receive_ack(
                text.epoch,
                ingress.interface_index,
                ingress.source,
                Some(&peer),
                bytes,
            );
            return Ok(());
        }
        let Some(ack) = outcome.ack else {
            return Ok(());
        };
        if *ack_budget == 0 {
            return Ok(());
        }
        self.transport
            .preflight_text(text.selection, ack.destination)?;
        if text
            .policy
            .admit_outbound(now, table, &peer)
            .map_err(|_| invalid("text outbound policy failed"))?
            != Admission::Allowed
        {
            return Ok(());
        }
        *ack_budget -= 1;
        let bytes = self.identity.encode_ack(ack.original_packet_number)?;
        self.transport
            .send_text(text.selection, ack.destination, &bytes)
    }

    // Reserve an attempt only after the caller has checked native preflight
    // and charged the same C1 buckets used by ACKs. A transport error is
    // conservatively indeterminate; poll/submit then closes the session.
    fn dispatch_attempt(
        transport: &mut T,
        text: &mut TextReceiver,
        id: MessageId,
        peer: &PeerKey,
    ) -> io::Result<()> {
        let token = text
            .send
            .begin_attempt(id, Some(peer))
            .map_err(|_| invalid("invalid send attempt"))?;
        let record = text
            .send
            .record(id)
            .ok_or_else(|| invalid("missing send record"))?;
        let result = transport.send_text(text.selection, peer.endpoint, record.datagram());
        text.send
            .record_attempt_result(
                token,
                if result.is_ok() {
                    LocalSendResult::Submitted
                } else {
                    LocalSendResult::Indeterminate
                },
            )
            .map_err(|_| invalid("invalid send result"))?;
        result
    }

    fn retry_ready(&mut self, now: Duration) -> io::Result<()> {
        let Some(text) = self.text.as_ref() else {
            return Ok(());
        };
        let mut ready = text.send.ready_ids();
        if let Some(cursor) = text.retry_cursor {
            let start = ready.partition_point(|id| *id <= cursor);
            ready.rotate_left(start);
        }
        for id in ready.into_iter().take(MAX_RETRY_CANDIDATES_PER_POLL) {
            self.refresh_text(now, &[])?;
            let text = self
                .text
                .as_mut()
                .ok_or_else(|| invalid("missing text state"))?;
            text.retry_cursor = Some(id);
            let Some(record) = text.send.record(id) else {
                continue;
            };
            let peer = record.peer().clone();
            if record.status().is_terminal() || !text.policy.has_grant(&peer) {
                continue;
            }
            let table = self
                .scheduler
                .as_ref()
                .ok_or_else(|| invalid("discovery session ended"))?
                .peers();
            self.transport
                .preflight_text(text.selection, peer.endpoint)?;
            if text
                .policy
                .admit_outbound(now, table, &peer)
                .map_err(|_| invalid("text outbound policy failed"))?
                == Admission::Allowed
            {
                Self::dispatch_attempt(&mut self.transport, text, id, &peer)?;
            }
        }
        Ok(())
    }

    // Product queue admission never performs a UDP submission or charges an
    // outbound token. The poll path independently checks grants, native route,
    // capacity of each attempt and the ACK/retry budget.
    fn queue_text(
        &mut self,
        now: Duration,
        request: TextQueueRequest<'_>,
    ) -> Result<MessageId, TextQueueError> {
        let result = self.queue_text_inner(now, request);
        if result == Err(TextQueueError::SessionFault) {
            self.abort();
        }
        result
    }

    fn queue_text_inner(
        &mut self,
        now: Duration,
        request: TextQueueRequest<'_>,
    ) -> Result<MessageId, TextQueueError> {
        if self.scheduler.is_none() || self.pending_text.is_some() {
            return Err(TextQueueError::Inactive);
        }
        let text = self.text.as_ref().ok_or(TextQueueError::Inactive)?;
        if request.session == 0 || request.session != text.epoch {
            return Err(TextQueueError::SessionMismatch);
        }
        if self.transport.is_revoked() {
            return Err(TextQueueError::SessionFault);
        }
        self.refresh_text(now, &[])
            .map_err(|_| TextQueueError::SessionFault)?;
        let text = self.text.as_mut().ok_or(TextQueueError::SessionFault)?;
        // Refresh can synchronously revoke the consumer even when this
        // particular peer remains authorized. Recheck before reserving a number.
        if !text.policy.has_grant(request.peer)
            || text
                .consumer
                .as_ref()
                .is_some_and(|sink| !sink.is_live(text.epoch))
        {
            return Err(TextQueueError::Unauthorized);
        }
        text.send
            .check_capacity(request.peer)
            .map_err(queue_error)?;
        let sender_name =
            std::str::from_utf8(&self.identity.name).map_err(|_| TextQueueError::SessionFault)?;
        let sender_host =
            std::str::from_utf8(&self.identity.host).map_err(|_| TextQueueError::SessionFault)?;
        // Reject malformed body/encoding or an envelope that cannot fit
        // even with the shortest wire number, before reserving a number.
        TextEnvelope {
            packet_number: 1,
            sender_name,
            sender_host,
            encoding: request.encoding,
            payload: TextPayload::Message {
                body: request.body,
                request_ack: request.request_ack,
            },
        }
        .encode()
        .map_err(|_| TextQueueError::InvalidDraft)?;
        let packet_number = self
            .identity
            .numbers
            .text()
            .map_err(|_| TextQueueError::SessionFault)?;
        // The real number may require more digits. Enqueue validates the
        // complete actual datagram; a spent number is never returned.
        text.send
            .enqueue(TextDraft {
                peer: request.peer,
                packet_number,
                sender_name,
                sender_host,
                encoding: request.encoding,
                body: request.body,
                request_ack: request.request_ack,
            })
            .map_err(queue_error)
    }

    // Fixture-only caller-driven initial submission. No unbounded pending
    // draft queue; None means the caller must not assume a message exists.
    #[cfg(test)]
    fn submit_text(
        &mut self,
        now: Duration,
        peer: &PeerKey,
        body: &str,
        request_ack: bool,
    ) -> io::Result<Option<MessageId>> {
        let result = self.submit_text_inner(now, peer, body, request_ack);
        if result.is_err() {
            self.abort();
        }
        result
    }

    #[cfg(test)]
    fn submit_text_inner(
        &mut self,
        now: Duration,
        peer: &PeerKey,
        body: &str,
        request_ack: bool,
    ) -> io::Result<Option<MessageId>> {
        self.refresh_text(now, &[])?;
        let Some(text) = self.text.as_mut() else {
            return Ok(None);
        };
        if !text.policy.has_grant(peer) || text.send.check_capacity(peer).is_err() {
            return Ok(None);
        }
        let table = self
            .scheduler
            .as_ref()
            .ok_or_else(|| invalid("discovery session ended"))?
            .peers();
        self.transport
            .preflight_text(text.selection, peer.endpoint)?;
        if text
            .policy
            .admit_outbound(now, table, peer)
            .map_err(|_| invalid("text outbound policy failed"))?
            != Admission::Allowed
        {
            return Ok(None);
        }
        let packet_number = self.identity.numbers.text()?;
        let sender_name = std::str::from_utf8(&self.identity.name)
            .map_err(|_| invalid("invalid text identity"))?;
        let sender_host = std::str::from_utf8(&self.identity.host)
            .map_err(|_| invalid("invalid text identity"))?;
        let encoding = if sender_name.is_ascii() && sender_host.is_ascii() && body.is_ascii() {
            TextEncoding::Ascii
        } else {
            TextEncoding::Utf8
        };
        let Ok(id) = text.send.enqueue(TextDraft {
            peer,
            packet_number,
            sender_name,
            sender_host,
            encoding,
            body,
            request_ack,
        }) else {
            // The number was already reserved and is never returned.
            return Ok(None);
        };
        Self::dispatch_attempt(&mut self.transport, text, id, peer)?;
        Ok(Some(id))
    }

    fn poll_inner(&mut self, now: Duration) -> io::Result<Vec<PeerChange>> {
        let tick = self
            .scheduler()?
            .tick(now)
            .map_err(|_| invalid("invalid discovery clock"))?;
        let mut changes = tick.changes;
        self.refresh_text(now, &changes)?;
        let mut ack_budget = MAX_ACKS_PER_POLL;
        for action in tick.actions {
            self.send(action)?;
        }
        let retry_first = self.text.as_mut().is_some_and(|text| {
            text.retry_first = !text.retry_first;
            text.retry_first
        });
        if retry_first {
            self.retry_ready(now)?;
        }
        for _ in 0..MAX_RECEIVE_ATTEMPTS {
            let (ingress, bytes) = match self.transport.receive() {
                Ok(Some(packet)) => packet,
                Ok(None) => break,
                Err(error)
                    if error.kind() == io::ErrorKind::InvalidData
                        && !self.transport.is_revoked() =>
                {
                    continue;
                }
                Err(error) => return Err(error),
            };
            if self.text.is_some() && TextEnvelope::parse(&bytes).is_ok() {
                self.receive_text(now, ingress, &bytes, &mut ack_budget)?;
                continue;
            }
            if let IngressOutcome::Observed { observation, reply } = self
                .scheduler()?
                .receive(now, ingress, &bytes)
                .map_err(|_| invalid("discovery observation failed"))?
            {
                self.refresh_text(now, &observation.changes)?;
                changes.extend(observation.changes);
                if let Some(action) = reply {
                    self.send(action)?;
                }
            }
        }
        if !retry_first {
            self.retry_ready(now)?;
        }
        Ok(changes)
    }

    fn stop(&mut self, now: Duration) -> io::Result<Vec<PeerChange>> {
        let Some(mut scheduler) = self.scheduler.take() else {
            return Ok(Vec::new());
        };
        let result = (|| {
            let tick = scheduler
                .stop(now)
                .map_err(|_| invalid("invalid discovery clock"))?;
            for action in tick.actions {
                self.send(action)?;
            }
            Ok(tick.changes)
        })();
        self.abort();
        result
    }
}

impl<T: Transport> Drop for Session<T> {
    fn drop(&mut self) {
        self.abort();
    }
}

/// A synchronous caller-driven candidate; no implicit polling or retry.
/// All returned peer observations are unauthenticated and process-local.
/// On any terminal error, discard previously cached peer observations.
pub struct DiscoverySession {
    inner: Session<NativeUdp>,
}

impl DiscoverySession {
    /// Exactly one explicit interface. No socket is opened for invalid identity
    /// or selection count. Packet seed is caller supplied, not a durable ID.
    pub fn bind(
        selections: &[InterfaceSelection],
        name: &[u8],
        host: &[u8],
        packet_seed: u64,
    ) -> io::Result<Self> {
        let [selection] = selections else {
            return Err(invalid("exactly one discovery interface required"));
        };
        let identity = Identity::new(name, host, packet_seed)?;
        Self::bind_identity(*selection, identity)
    }

    /// Consume an already recovered, locked journal. No text grant is created;
    /// the caller is responsible for namespace authority and Daemon ownership.
    /// Failure burns the reserved range; there is no legacy fallback.
    pub fn bind_persistent(
        selections: &[InterfaceSelection],
        name: &[u8],
        host: &[u8],
        numbers: PersistentPacketNumbers,
    ) -> io::Result<Self> {
        let [selection] = selections else {
            return Err(invalid("exactly one discovery interface required"));
        };
        let identity = Identity::persistent(name, host, numbers)?;
        Self::bind_identity(*selection, identity)
    }

    /// Prepare an explicit text candidate before binding, with no active
    /// grant. Callers must independently authorize the isolated network,
    /// new identity namespace, and durable owner. No text is handled until
    /// activate_text succeeds after discovery. There is no legacy fallback.
    pub fn bind_persistent_text(
        selection: InterfaceSelection,
        name: &[u8],
        host: &[u8],
        numbers: PersistentPacketNumbers,
        allowlist: &[PeerKey],
    ) -> io::Result<Self> {
        let identity = Identity::persistent(name, host, numbers)?;
        let snapshot: Vec<_> = crate::snapshot()?
            .into_iter()
            .map(|row| row.interface)
            .collect();
        let pending = PendingText::new(&identity, selection, &snapshot, allowlist)?;
        let transport = NativeUdp::bind(selection)?;
        let scope = transport.scheduler_scope();
        if scope != pending.scope {
            return Err(invalid("text candidate scope changed during bind"));
        }
        let mut inner = Session::new(transport, scope, identity)?;
        inner.pending_text = Some(pending);
        Ok(Self { inner })
    }

    /// Structural check only. No readiness, epoch disclosure or grant.
    pub fn has_pending_text(&self) -> bool {
        self.inner.pending_text.is_some()
    }

    /// Query the candidate immediately after a poll, using that poll's
    /// monotonic time. This never grants permission or sends a packet.
    /// Scope/epoch failure revokes the session; false means keep waiting.
    /// Poll itself permanently closes an expired candidate.
    pub fn pending_text_ready(&mut self) -> io::Result<bool> {
        self.inner.pending_text_ready()
    }

    /// Call immediately after a successful pending poll. The epoch comes
    /// only from the verified persistent owner. This does not activate text.
    pub fn ready_text_epoch(&mut self) -> io::Result<Option<u64>> {
        self.inner.ready_text_epoch()
    }

    /// Consume the prepared allowlist once, after a successful poll observing
    /// every exact peer. No automatic grant, no retry or reauthorization.
    /// On any error the entire session is revoked.
    pub fn activate_text(&mut self) -> io::Result<()> {
        self.inner.activate_text()
    }

    /// Same one-shot grant checks as activate_text, plus a live consumer
    /// for the persistent epoch. No fallback to buffered reception. On error
    /// the candidate consumer is closed and the entire session is revoked.
    /// On success the owner retains the consumer until stop, abort or drop.
    pub fn activate_text_direct(&mut self, consumer: Box<dyn TextConsumer>) -> io::Result<()> {
        self.inner.activate_text_with(Some(consumer))
    }

    /// Current explicit grant count after a successful poll. None for
    /// discovery-only, pending, or terminated sessions. No I/O or grant.
    pub fn text_authorized_count(&self) -> Option<usize> {
        self.inner.text_authorized_count()
    }

    /// Accept one draft into the existing bounded send state, after refreshing
    /// the exact current grant. The owner supplies monotonic elapsed time, not
    /// an IPC/client timestamp. Success is local queue acceptance, not a sent
    /// datagram or delivery receipt. Only a subsequent poll can submit it.
    /// The application owner must independently authorize its consumer and
    /// must not expose this entry point through an unapproved IPC path.
    pub fn queue_text(
        &mut self,
        now: Duration,
        request: TextQueueRequest<'_>,
    ) -> Result<MessageId, TextQueueError> {
        self.inner.queue_text(now, request)
    }

    /// Transfer a bounded batch of already admitted state after a successful
    /// poll. None for discovery-only, pending, or terminated sessions.
    /// Does not poll, grant, send, acknowledge, or remove dedup records.
    /// The caller owns this volatile batch and must discard it on revocation.
    /// Direct mode delivers synchronously during poll, so received is empty
    /// and this method still transfers terminal send statuses.
    /// Terminal send status is not proof of delivery or user reading.
    pub fn take_text_batch(&mut self) -> Option<TextBatch> {
        self.inner.take_text_batch()
    }

    /// Consume at most MAX_TEXT_CONSUME_BATCH remaining send terminal results
    /// after an activated session ends. None for live or never-activated
    /// sessions; Some(empty) means the closed result cache is exhausted.
    /// No inbox, body, peer identity, wire number or transport is exposed.
    /// Does not reactivate, retransmit or reclaim persistent packet numbers.
    pub fn take_closed_text_results(&mut self) -> Option<Vec<(MessageId, SendStatus)>> {
        self.inner.take_closed_text_results()
    }

    /// As for ordinary discovery, additionally require the exact reviewed
    /// snapshot on the authorization actually used by the socket.
    pub fn bind_reviewed(
        selection: InterfaceSelection,
        name: &[u8],
        host: &[u8],
        packet_seed: u64,
        review: &[u8],
    ) -> io::Result<Self> {
        let identity = Identity::new(name, host, packet_seed)?;
        let transport = NativeUdp::bind_checked(selection, Some(review))?;
        Self::with_transport(transport, identity)
    }

    fn bind_identity(selection: InterfaceSelection, identity: Identity) -> io::Result<Self> {
        let transport = NativeUdp::bind(selection)?;
        Self::with_transport(transport, identity)
    }

    fn with_transport(transport: NativeUdp, identity: Identity) -> io::Result<Self> {
        let scope = transport.scheduler_scope();
        Ok(Self {
            inner: Session::new(transport, scope, identity)?,
        })
    }

    /// Use elapsed monotonic time. Bounds receive attempts, not wall-clock
    /// duration of native address and route queries. First poll announces.
    pub fn poll(&mut self, now: Duration) -> io::Result<Vec<PeerChange>> {
        self.inner.poll(now)
    }

    /// None after permanent termination; never expose a stale online table.
    pub fn peers(&self) -> Option<&PeerTable> {
        self.inner.scheduler.as_ref().map(DiscoveryScheduler::peers)
    }

    /// Attempt EXIT once, then close even on failure. No retransmission.
    /// All observations are invalidated regardless of the result.
    pub fn stop(&mut self, now: Duration) -> io::Result<Vec<PeerChange>> {
        self.inner.stop(now)
    }

    /// Cancel without sending EXIT. Dropping the session has the same effect.
    pub fn abort(&mut self) {
        self.inner.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lanlink_core::discovery_policy::DISCOVERY_PORT;
    use lanlink_core::peer_table::ChangeKind;
    use std::collections::VecDeque;
    use std::net::{Ipv4Addr, SocketAddrV4};

    #[derive(Default)]
    struct Fake {
        queue: VecDeque<io::Result<Option<Packet>>>,
        sent: Vec<(DiscoveryAction, Vec<u8>)>,
        attempts: usize,
        revoked: bool,
        fail_send: bool,
        fail_preflight: bool,
        fail_text_send: bool,
        snapshot: Vec<InterfaceAddress>,
        text_sent: Vec<(InterfaceSelection, SocketAddrV4, Vec<u8>)>,
        preflights: usize,
    }

    impl Transport for Fake {
        fn send(&mut self, action: DiscoveryAction, bytes: &[u8]) -> io::Result<()> {
            if self.fail_send || self.revoked {
                return Err(io::Error::other("synthetic send failure"));
            }
            self.sent.push((action, bytes.to_vec()));
            Ok(())
        }

        fn receive(&mut self) -> io::Result<Option<Packet>> {
            self.attempts += 1;
            self.queue.pop_front().unwrap_or(Ok(None))
        }

        fn text_snapshot(&mut self) -> io::Result<Vec<InterfaceAddress>> {
            Ok(self.snapshot.clone())
        }

        fn preflight_text(
            &mut self,
            interface: InterfaceSelection,
            destination: SocketAddrV4,
        ) -> io::Result<()> {
            self.preflights += 1;
            assert_eq!(interface, selection());
            assert_eq!(destination.port(), DISCOVERY_PORT);
            if self.fail_preflight {
                return Err(io::Error::other("synthetic preflight failure"));
            }
            Ok(())
        }

        fn send_text(
            &mut self,
            interface: InterfaceSelection,
            destination: SocketAddrV4,
            bytes: &[u8],
        ) -> io::Result<()> {
            if self.fail_text_send || self.revoked {
                return Err(io::Error::other("synthetic text send failure"));
            }
            self.text_sent
                .push((interface, destination, bytes.to_vec()));
            Ok(())
        }

        fn is_revoked(&self) -> bool {
            self.revoked
        }

        fn revoke(&mut self) {
            self.revoked = true;
        }
    }

    fn selection() -> InterfaceSelection {
        InterfaceSelection {
            index: 7,
            address: Ipv4Addr::new(192, 0, 2, 1),
            prefix: 24,
        }
    }

    fn session() -> Session<Fake> {
        let selection = selection();
        let scope = AuthorizedInterfaces::select(
            &[InterfaceAddress {
                selection,
                up: true,
                broadcast_capable: true,
            }],
            &[selection],
        )
        .unwrap();
        Session::new(
            Fake::default(),
            scope,
            Identity::new(b"local", b"host", 10).unwrap(),
        )
        .unwrap()
    }

    fn packet() -> Packet {
        (
            Ingress {
                interface_index: selection().index,
                source: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 2), DISCOVERY_PORT),
                destination: SocketAddrV4::new(selection().address, DISCOVERY_PORT),
            },
            b"1:1:remote:host:1:".to_vec(),
        )
    }

    fn key(n: u8) -> PeerKey {
        PeerKey {
            interface_scope: selection().index,
            endpoint: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, n), DISCOVERY_PORT),
            sender_name: b"remote".to_vec(),
            sender_host: b"host".to_vec(),
        }
    }

    fn text_packet(n: u8, number: u32, request_ack: bool) -> Packet {
        let (mut ingress, _) = packet();
        ingress.source = key(n).endpoint;
        let bytes = TextEnvelope {
            packet_number: number,
            sender_name: "remote",
            sender_host: "host",
            encoding: TextEncoding::Ascii,
            payload: TextPayload::Message {
                body: "fixture",
                request_ack,
            },
        }
        .encode()
        .unwrap();
        (ingress, bytes)
    }

    fn enqueue(session: &mut Session<Fake>, packet: Packet) {
        session.transport.queue.push_back(Ok(Some(packet)));
    }

    // The fake fixture selects the shared source before the first discovery
    // header, and explicitly grants only peers observed in that same scope.
    fn text_session(peers: &[u8], last: u32) -> Session<Fake> {
        let numbers = SharedPacketNumbers::new(1, 10, last).unwrap();
        let epoch = numbers.epoch();
        text_session_with_numbers(peers, Numbers::Shared(numbers), epoch)
    }

    fn text_session_with_numbers(peers: &[u8], numbers: Numbers, epoch: u64) -> Session<Fake> {
        let mut session = session();
        session.identity.numbers = numbers;
        session.transport.snapshot = vec![InterfaceAddress {
            selection: selection(),
            up: true,
            broadcast_capable: true,
        }];
        for &n in peers {
            let (mut ingress, bytes) = packet();
            ingress.source = key(n).endpoint;
            enqueue(&mut session, (ingress, bytes));
        }
        session.poll(Duration::ZERO).unwrap();
        let keys: Vec<_> = peers.iter().copied().map(key).collect();
        let policy = TextPolicy::new(
            Duration::ZERO,
            &session.transport.snapshot,
            selection(),
            &keys,
            session.scheduler.as_ref().unwrap().peers(),
        )
        .unwrap();
        session.text = Some(TextReceiver {
            consumer: None,
            selection: selection(),
            policy,
            inbox: TextInbox::new(ReceivePolicy::default()).unwrap(),
            epoch,
            send: SendState::new(epoch).unwrap(),
            retry_cursor: None,
            retry_first: false,
            closed_results: Vec::new(),
        });
        session
    }

    fn ack_packet(n: u8, header: u32, original: u32) -> Packet {
        let (mut ingress, _) = packet();
        ingress.source = key(n).endpoint;
        let bytes = TextEnvelope {
            packet_number: header,
            sender_name: "remote",
            sender_host: "host",
            encoding: TextEncoding::Ascii,
            payload: TextPayload::Ack {
                original_packet_number: original,
            },
        }
        .encode()
        .unwrap();
        (ingress, bytes)
    }

    fn submitted(session: &mut Session<Fake>, n: u8, now: u64, ack: bool) -> MessageId {
        session
            .submit_text(Duration::from_secs(now), &key(n), "fixture", ack)
            .unwrap()
            .unwrap()
    }

    fn send_record(session: &Session<Fake>, id: MessageId) -> &lanlink_core::text_send::SendRecord {
        session.text.as_ref().unwrap().send.record(id).unwrap()
    }

    struct JournalFixture(std::path::PathBuf);

    impl JournalFixture {
        fn new() -> Self {
            use std::sync::atomic::{AtomicU64, Ordering};
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let directory = std::env::temp_dir().join(format!(
                "lanlink-session-journal-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&directory).unwrap();
            let fixture = Self(directory);
            PersistentPacketNumbers::provision(&fixture.path()).unwrap();
            fixture
        }

        fn path(&self) -> std::path::PathBuf {
            self.0.join("numbers")
        }

        fn open(&self) -> PersistentPacketNumbers {
            PersistentPacketNumbers::open(&self.path()).unwrap()
        }
    }

    impl Drop for JournalFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn pending_session(fixture: &JournalFixture) -> Session<Fake> {
        let mut session = session();
        session.identity = Identity::persistent(b"local", b"host", fixture.open()).unwrap();
        session.transport.snapshot = vec![InterfaceAddress {
            selection: selection(),
            up: true,
            broadcast_capable: true,
        }];
        session.pending_text = Some(
            PendingText::new(
                &session.identity,
                selection(),
                &session.transport.snapshot,
                &[key(2)],
            )
            .unwrap(),
        );
        session
    }

    #[derive(Default)]
    struct ConsumerState {
        live_epoch: Option<u64>,
        full: bool,
        calls: usize,
        queued: Option<ReceivedText>,
        writing: Option<ReceivedText>,
        revoked: Vec<(u64, PeerKey)>,
        closes: usize,
    }

    #[derive(Clone, Default)]
    struct TestConsumer(std::sync::Arc<std::sync::Mutex<ConsumerState>>);

    impl TestConsumer {
        fn state(&self) -> std::sync::MutexGuard<'_, ConsumerState> {
            self.0.lock().unwrap()
        }
    }

    impl TextConsumer for TestConsumer {
        fn is_live(&self, epoch: u64) -> bool {
            self.state().live_epoch == Some(epoch)
        }

        fn accept(&mut self, epoch: u64, item: ReceivedText) -> bool {
            let mut state = self.state();
            assert_eq!(state.live_epoch, Some(epoch));
            state.calls += 1;
            if state.full || state.queued.is_some() {
                return false;
            }
            state.queued = Some(item);
            true
        }

        fn revoke_peer(&mut self, epoch: u64, peer: &PeerKey) {
            let mut state = self.state();
            state.revoked.push((epoch, peer.clone()));
            state.queued = None;
            state.writing = None;
        }

        fn close(&mut self) {
            let mut state = self.state();
            state.live_epoch = None;
            state.closes += 1;
            state.queued = None;
            state.writing = None;
        }
    }

    fn direct_session(fixture: &JournalFixture) -> (Session<Fake>, TestConsumer) {
        let mut session = pending_session(fixture);
        let sink = TestConsumer::default();
        sink.state().live_epoch = Some(1);
        enqueue(&mut session, packet());
        session.poll(Duration::ZERO).unwrap();
        session
            .activate_text_with(Some(Box::new(sink.clone())))
            .unwrap();
        (session, sink)
    }

    #[test]
    fn direct_activation_requires_both_current_consumer_and_exact_peer() {
        for (epoch, observed) in [(None, true), (Some(2), true), (Some(1), false)] {
            let fixture = JournalFixture::new();
            let mut session = pending_session(&fixture);
            let sink = TestConsumer::default();
            sink.state().live_epoch = epoch;
            if observed {
                enqueue(&mut session, packet());
            }
            session.poll(Duration::ZERO).unwrap();
            assert!(
                session
                    .activate_text_with(Some(Box::new(sink.clone())))
                    .is_err()
            );
            assert!(session.transport.revoked);
            assert!(session.text.is_none());
            assert!(session.activate_text().is_err());
            assert_eq!(sink.state().closes, 1);
        }
    }

    #[test]
    fn direct_poll_requires_admission_before_ack_and_never_buffers_a_copy() {
        let fixture = JournalFixture::new();
        let (mut session, sink) = direct_session(&fixture);
        sink.state().full = true;
        enqueue(&mut session, text_packet(3, 77, true));
        enqueue(&mut session, text_packet(2, 77, true));
        session.poll(Duration::ZERO).unwrap();
        assert_eq!(sink.state().calls, 1);
        assert_eq!(session.transport.preflights, 0);
        assert!(session.transport.text_sent.is_empty());
        sink.state().full = false;
        enqueue(&mut session, text_packet(2, 77, true));
        session.poll(Duration::from_secs(1)).unwrap();
        let item = sink.state().queued.take().unwrap();
        assert_eq!(item.peer, key(2));
        assert_eq!(item.packet_number, 77);
        assert_eq!(item.body, "fixture");
        assert!(session.take_text_batch().unwrap().received.is_empty());
        assert_eq!(session.transport.text_sent.len(), 1);
        let ack = TextEnvelope::parse(&session.transport.text_sent[0].2).unwrap();
        assert_eq!(ack.packet_number, 3);
        assert_eq!(
            ack.payload,
            TextPayload::Ack {
                original_packet_number: 77
            }
        );
    }

    #[test]
    fn direct_poll_rechecks_epoch_for_duplicates_and_new_messages() {
        let fixture = JournalFixture::new();
        let (mut session, sink) = direct_session(&fixture);
        enqueue(&mut session, text_packet(2, 77, true));
        session.poll(Duration::ZERO).unwrap();
        sink.state().queued = None;
        sink.state().live_epoch = Some(2);
        enqueue(&mut session, text_packet(2, 77, true));
        enqueue(&mut session, text_packet(2, 78, true));
        session.poll(Duration::from_secs(1)).unwrap();
        assert_eq!(sink.state().calls, 1);
        assert_eq!(session.transport.text_sent.len(), 1);
        sink.state().live_epoch = Some(1);
        enqueue(&mut session, text_packet(2, 77, true));
        enqueue(&mut session, text_packet(2, 78, false));
        session.poll(Duration::from_secs(2)).unwrap();
        assert_eq!(session.transport.text_sent.len(), 2);
        assert_eq!(sink.state().calls, 2);
        assert_eq!(sink.state().queued.take().unwrap().packet_number, 78);
    }

    #[test]
    fn direct_queue_rechecks_consumer_before_spending_numbers() {
        let fixture = JournalFixture::new();
        let (mut session, sink) = direct_session(&fixture);
        let peer = key(2);
        sink.state().live_epoch = None;
        assert_eq!(
            session.queue_text(Duration::ZERO, queue_request(&peer)),
            Err(TextQueueError::Unauthorized)
        );
        sink.state().live_epoch = Some(1);
        let id = session
            .queue_text(Duration::ZERO, queue_request(&peer))
            .unwrap();
        assert_eq!(id.sequence, 1);
        assert_eq!(send_record(&session, id).packet_number(), 3);
        assert!(session.transport.text_sent.is_empty());
    }

    #[test]
    fn direct_inbound_ack_still_completes_send_after_consumer_loss() {
        let fixture = JournalFixture::new();
        let (mut session, sink) = direct_session(&fixture);
        let peer = key(2);
        let mut request = queue_request(&peer);
        request.request_ack = true;
        let id = session.queue_text(Duration::ZERO, request).unwrap();
        session.poll(Duration::ZERO).unwrap();
        let original = send_record(&session, id).packet_number();
        sink.state().live_epoch = None;
        enqueue(&mut session, ack_packet(2, 80, original));
        session.poll(Duration::from_millis(10)).unwrap();
        assert_eq!(sink.state().calls, 0);
        let batch = session.take_text_batch().unwrap();
        assert_eq!(batch.completed, vec![(id, SendStatus::AckMatched)]);
        assert!(batch.received.is_empty());
        assert!(session.take_text_batch().unwrap().completed.is_empty());
    }

    #[test]
    fn direct_revocation_clears_queued_and_writing_on_poll_or_send_refresh() {
        for via_send in [false, true] {
            let fixture = JournalFixture::new();
            let (mut session, sink) = direct_session(&fixture);
            enqueue(&mut session, text_packet(2, 77, false));
            session.poll(Duration::ZERO).unwrap();
            {
                let mut state = sink.state();
                state.writing = state.queued.take();
                assert!(state.writing.is_some());
            }
            enqueue(&mut session, text_packet(2, 78, false));
            session.poll(Duration::from_secs(1)).unwrap();
            assert!(sink.state().queued.is_some());
            session.transport.snapshot.clear();
            let now = Duration::from_secs(2);
            if via_send {
                assert_eq!(
                    session.queue_text(now, queue_request(&key(2))),
                    Err(TextQueueError::Unauthorized)
                );
            } else {
                session.poll(now).unwrap();
            }
            assert_eq!(sink.state().revoked, vec![(1, key(2))]);
            assert!(sink.state().writing.is_none());
            assert!(sink.state().queued.is_none());
            assert_eq!(session.text_authorized_count(), Some(0));
        }
    }

    #[test]
    fn direct_close_invalidates_once_on_stop_drop_and_ack_preflight_failure() {
        for mode in ["stop", "drop", "fault"] {
            let fixture = JournalFixture::new();
            let (mut session, sink) = direct_session(&fixture);
            session.transport.fail_preflight = mode == "fault";
            enqueue(&mut session, text_packet(2, 77, true));
            let result = session.poll(Duration::ZERO);
            assert_eq!(sink.state().calls, 1);
            if mode == "fault" {
                assert!(result.is_err());
                assert!(session.transport.text_sent.is_empty());
                assert_eq!(sink.state().closes, 1);
                session.abort();
            } else {
                result.unwrap();
                assert!(sink.state().queued.is_some());
                if mode == "stop" {
                    session.stop(Duration::from_secs(1)).unwrap();
                    assert_eq!(sink.state().closes, 1);
                }
            }
            drop(session);
            assert_eq!(sink.state().closes, 1);
            assert!(sink.state().queued.is_none());
        }
    }

    fn queue_request(peer: &PeerKey) -> TextQueueRequest<'_> {
        TextQueueRequest {
            session: 1,
            peer,
            encoding: TextEncoding::Utf8,
            body: "fixture",
            request_ack: false,
        }
    }

    #[test]
    fn product_queue_accepts_only_after_activation_and_dispatches_only_on_poll() {
        let fixture = JournalFixture::new();
        let mut session = pending_session(&fixture);
        let peer = key(2);
        assert_eq!(
            session.queue_text(Duration::ZERO, queue_request(&peer)),
            Err(TextQueueError::Inactive)
        );
        enqueue(&mut session, packet());
        session.poll(Duration::ZERO).unwrap();
        assert_eq!(
            session.queue_text(Duration::ZERO, queue_request(&peer)),
            Err(TextQueueError::Inactive)
        );
        session.activate_text().unwrap();
        let id = session
            .queue_text(Duration::ZERO, queue_request(&peer))
            .unwrap();
        assert_eq!(
            id,
            MessageId {
                session: 1,
                sequence: 1,
            }
        );
        assert_eq!(send_record(&session, id).packet_number(), 3);
        assert_eq!(send_record(&session, id).status(), SendStatus::Queued);
        assert_eq!(send_record(&session, id).attempts(), 0);
        assert!(session.transport.text_sent.is_empty());
        assert_eq!(session.transport.preflights, 0);
        assert!(session.take_text_batch().unwrap().completed.is_empty());
        session.poll(Duration::ZERO).unwrap();
        assert_eq!(session.transport.text_sent.len(), 1);
        let wire = TextEnvelope::parse(&session.transport.text_sent[0].2).unwrap();
        assert_eq!(wire.packet_number, 3);
        assert_eq!(wire.encoding, TextEncoding::Utf8);
        assert_eq!(
            wire.payload,
            TextPayload::Message {
                body: "fixture",
                request_ack: false,
            }
        );
        assert_eq!(
            session.take_text_batch().unwrap().completed,
            vec![(id, SendStatus::SentWithoutAck)]
        );
        assert!(session.take_text_batch().unwrap().completed.is_empty());
    }

    #[test]
    fn product_queue_rejects_wrong_epoch_and_full_peer_without_spending_numbers() {
        let mut session = text_session(&[2], 100);
        let peer = key(2);
        for epoch in [0, 2] {
            let mut request = queue_request(&peer);
            request.session = epoch;
            assert_eq!(
                session.queue_text(Duration::ZERO, request),
                Err(TextQueueError::SessionMismatch)
            );
        }
        let mut wrong_scope = peer.clone();
        wrong_scope.interface_scope += 1;
        let mut wrong_port = peer.clone();
        wrong_port.endpoint.set_port(DISCOVERY_PORT + 1);
        let mut wrong_name = peer.clone();
        wrong_name.sender_name = b"other".to_vec();
        let mut wrong_host = peer.clone();
        wrong_host.sender_host = b"other".to_vec();
        for wrong in [key(3), wrong_scope, wrong_port, wrong_name, wrong_host] {
            assert_eq!(
                session.queue_text(Duration::ZERO, queue_request(&wrong)),
                Err(TextQueueError::Unauthorized)
            );
        }
        let id = session
            .queue_text(Duration::ZERO, queue_request(&peer))
            .unwrap();
        assert_eq!(id.sequence, 1);
        assert_eq!(send_record(&session, id).packet_number(), 12);
        assert_eq!(session.transport.preflights, 0);
        assert!(session.transport.text_sent.is_empty());
        session.abort();
        assert_eq!(
            session.queue_text(Duration::ZERO, queue_request(&peer)),
            Err(TextQueueError::Inactive)
        );
        assert_eq!(
            session.take_closed_text_results().unwrap(),
            vec![(id, SendStatus::CancelledUnsent)]
        );
    }

    #[test]
    fn product_queue_validates_encoding_and_actual_wire_length() {
        use lanlink_core::ipmsg_discovery::MAX_DATAGRAM_BYTES;
        let mut session = text_session(&[2], 100);
        let peer = key(2);
        for (encoding, body) in [
            (TextEncoding::Ascii, "你好"),
            (TextEncoding::Utf8, ""),
            (TextEncoding::Utf8, "bad\0body"),
        ] {
            let mut request = queue_request(&peer);
            request.encoding = encoding;
            request.body = body;
            assert_eq!(
                session.queue_text(Duration::ZERO, request),
                Err(TextQueueError::InvalidDraft)
            );
        }
        let shortest = TextEnvelope {
            packet_number: 1,
            sender_name: "local",
            sender_host: "host",
            encoding: TextEncoding::Utf8,
            payload: TextPayload::Message {
                body: "x",
                request_ack: false,
            },
        }
        .encode()
        .unwrap();
        let body = "x".repeat(MAX_DATAGRAM_BYTES - shortest.len() + 1);
        let mut request = queue_request(&peer);
        request.body = &body;
        // Packet 12 has one more digit; the spent number is not reused.
        assert_eq!(
            session.queue_text(Duration::ZERO, request),
            Err(TextQueueError::InvalidDraft)
        );
        let id = session
            .queue_text(Duration::ZERO, queue_request(&peer))
            .unwrap();
        assert_eq!(id.sequence, 1);
        assert_eq!(send_record(&session, id).packet_number(), 13);
        assert!(session.transport.text_sent.is_empty());
        assert!(!session.transport.revoked);
    }

    #[test]
    fn product_queue_capacity_counts_terminal_until_consumed_and_poll_limits_attempts() {
        use lanlink_core::text_send::MAX_SEND_RECORDS_PER_PEER;
        let mut session = text_session(&[2], 100);
        let peer = key(2);
        let mut ids = Vec::new();
        for _ in 0..MAX_SEND_RECORDS_PER_PEER {
            ids.push(
                session
                    .queue_text(Duration::ZERO, queue_request(&peer))
                    .unwrap(),
            );
        }
        assert_eq!(
            session.queue_text(Duration::ZERO, queue_request(&peer)),
            Err(TextQueueError::Capacity)
        );
        assert!(session.transport.text_sent.is_empty());
        session.poll(Duration::ZERO).unwrap();
        assert_eq!(session.transport.text_sent.len(), 4);
        assert_eq!(send_record(&session, ids[4]).status(), SendStatus::Queued);
        assert_eq!(send_record(&session, ids[4]).attempts(), 0);
        assert_eq!(
            session.queue_text(Duration::ZERO, queue_request(&peer)),
            Err(TextQueueError::Capacity)
        );
        assert_eq!(session.take_text_batch().unwrap().completed.len(), 4);
        let next = session
            .queue_text(Duration::ZERO, queue_request(&peer))
            .unwrap();
        assert_eq!(next.sequence, MAX_SEND_RECORDS_PER_PEER as u64 + 1);
        assert_eq!(
            send_record(&session, next).packet_number(),
            12 + MAX_SEND_RECORDS_PER_PEER as u32
        );
    }

    #[test]
    fn product_queue_refreshes_scope_and_never_restores_stale_grant() {
        let peer = key(2);
        let mut session = text_session(&[2], 100);
        let id = session
            .queue_text(Duration::ZERO, queue_request(&peer))
            .unwrap();
        session.transport.snapshot.clear();
        assert_eq!(
            session.queue_text(Duration::ZERO, queue_request(&peer)),
            Err(TextQueueError::Unauthorized)
        );
        assert_eq!(
            send_record(&session, id).status(),
            SendStatus::CancelledUnsent
        );
        assert!(session.transport.text_sent.is_empty());

        let mut session = text_session(&[2], 100);
        let stale = Duration::from_secs(60);
        assert_eq!(
            session.queue_text(stale, queue_request(&peer)),
            Err(TextQueueError::Unauthorized)
        );
        let (ingress, _) = packet();
        enqueue(&mut session, (ingress, b"1:2:remote:host:1:".to_vec()));
        session.poll(stale).unwrap();
        assert!(
            session
                .scheduler
                .as_ref()
                .unwrap()
                .peers()
                .is_online_at(&peer, stale)
        );
        assert_eq!(
            session.queue_text(stale, queue_request(&peer)),
            Err(TextQueueError::Unauthorized)
        );
        assert!(session.transport.text_sent.is_empty());
    }

    #[test]
    fn product_queue_expiry_and_native_preflight_failure_never_submit() {
        let peer = key(2);
        let mut session = text_session(&[2], 100);
        let id = session
            .queue_text(Duration::ZERO, queue_request(&peer))
            .unwrap();
        session.poll(Duration::from_secs(10)).unwrap();
        assert_eq!(
            session.take_text_batch().unwrap().completed,
            vec![(id, SendStatus::ExpiredUnsent)]
        );
        assert!(session.transport.text_sent.is_empty());
        assert_eq!(session.transport.preflights, 0);

        let mut session = text_session(&[2], 100);
        let id = session
            .queue_text(Duration::ZERO, queue_request(&peer))
            .unwrap();
        session.transport.fail_preflight = true;
        assert!(session.poll(Duration::ZERO).is_err());
        assert!(session.transport.revoked);
        assert!(session.transport.text_sent.is_empty());
        assert_eq!(
            session.take_closed_text_results().unwrap(),
            vec![(id, SendStatus::CancelledUnsent)]
        );
    }

    #[test]
    fn product_queue_clock_regression_and_number_exhaustion_close_owner() {
        let peer = key(2);
        let mut session = text_session(&[2], 100);
        let id = session
            .queue_text(Duration::from_secs(1), queue_request(&peer))
            .unwrap();
        assert_eq!(
            session.queue_text(Duration::ZERO, queue_request(&peer)),
            Err(TextQueueError::SessionFault)
        );
        assert!(session.transport.revoked);
        assert_eq!(
            session.take_closed_text_results().unwrap(),
            vec![(id, SendStatus::CancelledUnsent)]
        );

        let mut session = text_session(&[2], 11);
        assert_eq!(
            session.queue_text(Duration::ZERO, queue_request(&peer)),
            Err(TextQueueError::SessionFault)
        );
        assert!(session.transport.revoked);
        assert!(session.transport.text_sent.is_empty());
    }

    #[test]
    fn pending_text_requires_exact_discovery_and_explicit_activation() {
        let fixture = JournalFixture::new();
        let mut session = pending_session(&fixture);
        enqueue(&mut session, packet());
        enqueue(&mut session, text_packet(2, 77, true));
        session.poll(Duration::ZERO).unwrap();
        assert!(session.text.is_none());
        assert!(session.transport.text_sent.is_empty());
        session.activate_text().unwrap();
        assert!(session.pending_text.is_none());
        let text = session.text.as_ref().unwrap();
        assert_eq!(text.epoch, 1);
        assert_eq!(text.policy.authorized_count(), 1);
        assert!(text.inbox.is_empty());
        enqueue(&mut session, text_packet(3, 77, true));
        enqueue(&mut session, text_packet(2, 77, true));
        session.poll(Duration::from_secs(1)).unwrap();
        assert_eq!(session.transport.text_sent.len(), 1);
        let ack = TextEnvelope::parse(&session.transport.text_sent[0].2).unwrap();
        assert_eq!(ack.packet_number, 3);
        assert_eq!(session.text.as_ref().unwrap().inbox.len(), 1);
        assert!(session.activate_text().is_err());
        assert!(session.transport.revoked);
        assert!(session.scheduler.is_none());
    }

    #[test]
    fn pending_readiness_is_not_a_grant_and_wrong_peer_does_not_satisfy_it() {
        let fixture = JournalFixture::new();
        let mut session = pending_session(&fixture);
        assert!(!session.pending_text_ready().unwrap());
        let (mut ingress, bytes) = packet();
        ingress.source = key(3).endpoint;
        enqueue(&mut session, (ingress, bytes));
        session.poll(Duration::ZERO).unwrap();
        assert!(!session.pending_text_ready().unwrap());
        enqueue(&mut session, packet());
        session.poll(Duration::from_secs(1)).unwrap();
        assert!(session.pending_text_ready().unwrap());
        assert!(session.text.is_none());
        assert!(session.transport.text_sent.is_empty());
        session.activate_text().unwrap();
        assert!(session.pending_text.is_none());
    }

    #[test]
    fn ready_epoch_requires_exact_peer_and_does_not_reset_deadline() {
        let fixture = JournalFixture::new();
        let mut session = pending_session(&fixture);
        assert_eq!(session.ready_text_epoch().unwrap(), None);
        session.poll(Duration::ZERO).unwrap();
        assert_eq!(session.ready_text_epoch().unwrap(), None);
        enqueue(&mut session, packet());
        session.poll(Duration::from_secs(1)).unwrap();
        assert_eq!(session.ready_text_epoch().unwrap(), Some(1));
        assert!(session.text.is_none());
        assert!(session.transport.text_sent.is_empty());
        assert!(session.poll(TEXT_CANDIDATE_TIMEOUT).is_err());
        assert!(session.ready_text_epoch().is_err());
        assert!(session.transport.revoked);
    }

    #[test]
    fn pending_timeout_is_terminal_and_does_not_extend_on_poll() {
        let fixture = JournalFixture::new();
        let mut session = pending_session(&fixture);
        let start = Duration::from_secs(5);
        session.poll(start).unwrap();
        session
            .poll(start + TEXT_CANDIDATE_TIMEOUT - Duration::from_millis(1))
            .unwrap();
        enqueue(&mut session, packet());
        let attempts = session.transport.attempts;
        assert!(session.poll(start + TEXT_CANDIDATE_TIMEOUT).is_err());
        assert_eq!(session.transport.attempts, attempts);
        assert!(session.transport.revoked);
        assert!(session.pending_text.is_none());
        assert!(session.text.is_none());
        assert!(session.activate_text().is_err());
        assert!(session.transport.text_sent.is_empty());
    }

    #[test]
    fn pending_readiness_scope_change_closes_candidate() {
        let fixture = JournalFixture::new();
        let mut session = pending_session(&fixture);
        enqueue(&mut session, packet());
        session.poll(Duration::ZERO).unwrap();
        session.transport.snapshot.clear();
        assert!(session.pending_text_ready().is_err());
        assert!(session.transport.revoked);
        assert!(session.pending_text.is_none());
        assert!(session.text.is_none());
    }

    #[test]
    fn pending_text_rejects_missing_exact_peer_or_changed_scope() {
        for changed in [false, true] {
            let fixture = JournalFixture::new();
            let mut session = pending_session(&fixture);
            if changed {
                enqueue(&mut session, packet());
            } else {
                let (mut ingress, bytes) = packet();
                ingress.source = key(3).endpoint;
                enqueue(&mut session, (ingress, bytes));
            }
            session.poll(Duration::ZERO).unwrap();
            if changed {
                session.transport.snapshot.clear();
            }
            assert!(session.activate_text().is_err());
            assert!(session.transport.revoked);
            assert!(session.pending_text.is_none());
            assert!(session.text.is_none());
            assert!(session.transport.text_sent.is_empty());
        }
    }

    #[test]
    fn pending_text_cannot_activate_before_first_poll_or_use_legacy_numbers() {
        let fixture = JournalFixture::new();
        let mut session = pending_session(&fixture);
        let legacy = Identity::new(b"local", b"host", 10).unwrap();
        assert!(
            PendingText::new(&legacy, selection(), &session.transport.snapshot, &[key(2)],)
                .is_err()
        );
        assert!(session.activate_text().is_err());
        assert!(session.transport.revoked);
        assert!(session.transport.sent.is_empty());
        assert!(session.transport.text_sent.is_empty());
    }

    #[test]
    fn candidate_rejects_discovery_only_identity_and_epoch_mismatch() {
        let fixture = JournalFixture::new();
        let mut session = pending_session(&fixture);
        let keys = [key(2)];
        session.identity.name = vec![0xff];
        assert!(
            PendingText::new(
                &session.identity,
                selection(),
                &session.transport.snapshot,
                &keys,
            )
            .is_err()
        );
        session.identity.name = b"local".to_vec();
        enqueue(&mut session, packet());
        session.poll(Duration::ZERO).unwrap();
        session.pending_text.as_mut().unwrap().epoch += 1;
        assert!(session.activate_text().is_err());
        assert!(session.transport.revoked);
        assert!(session.text.is_none());
        assert!(session.transport.text_sent.is_empty());
    }

    #[test]
    fn persistent_session_shares_wire_numbers_and_burns_unused_range() {
        let fixture = JournalFixture::new();
        let numbers = fixture.open();
        let epoch = numbers.epoch();
        let through = numbers.reserved_through();
        let mut session = text_session_with_numbers(&[2], Numbers::Persistent(numbers), epoch);
        for (index, (_, bytes)) in session.transport.sent.iter().enumerate() {
            assert_eq!(
                DiscoveryEnvelope::parse(bytes).unwrap().packet_number,
                index as u64 + 1
            );
        }
        assert_eq!(session.transport.sent.len(), 2);
        let id = submitted(&mut session, 2, 0, true);
        assert_eq!(id.session, epoch);
        assert_eq!(send_record(&session, id).packet_number(), 3);
        let original = session.transport.text_sent[0].2.clone();
        session.poll(Duration::from_secs(2)).unwrap();
        assert_eq!(session.transport.text_sent.len(), 2);
        assert_eq!(session.transport.text_sent[1].2, original);
        enqueue(&mut session, text_packet(2, 77, true));
        session.poll(Duration::from_secs(3)).unwrap();
        assert_eq!(session.transport.text_sent.len(), 3);
        let ack = TextEnvelope::parse(&session.transport.text_sent[2].2).unwrap();
        assert_eq!(ack.packet_number, 4);
        assert_eq!(
            ack.payload,
            TextPayload::Ack {
                original_packet_number: 77
            }
        );
        let next = submitted(&mut session, 2, 3, false);
        assert_eq!(send_record(&session, next).packet_number(), 5);
        session.stop(Duration::from_secs(3)).unwrap();
        assert_eq!(
            DiscoveryEnvelope::parse(&session.transport.sent.last().unwrap().1)
                .unwrap()
                .packet_number,
            6
        );
        assert!(session.transport.revoked);
        assert!(session.identity.numbers.text().is_err());
        assert!(PersistentPacketNumbers::open(&fixture.path()).is_err());
        drop(session);
        let mut reopened = fixture.open();
        assert_eq!(reopened.epoch(), epoch + 1);
        assert_eq!(reopened.allocate().unwrap(), through + 1);
    }

    #[test]
    fn closed_persistent_source_revokes_session_without_emitting_packet() {
        let fixture = JournalFixture::new();
        let mut session = session();
        session.identity = Identity::persistent(b"local", b"host", fixture.open()).unwrap();
        session.identity.numbers.close();
        assert!(session.poll(Duration::ZERO).is_err());
        assert!(session.transport.revoked);
        assert!(session.scheduler.is_none());
        assert!(session.transport.sent.is_empty());
        assert!(session.transport.text_sent.is_empty());
        assert!(session.poll(Duration::ZERO).is_err());
        assert!(PersistentPacketNumbers::open(&fixture.path()).is_err());
    }

    #[test]
    fn persistent_bind_rejects_invalid_input_without_opening_socket() {
        let fixture = JournalFixture::new();
        let numbers = fixture.open();
        let through = numbers.reserved_through();
        assert!(DiscoverySession::bind_persistent(&[], b"local", b"host", numbers).is_err());
        let numbers = fixture.open();
        assert_eq!(numbers.epoch(), 2);
        assert_eq!(numbers.reserved_through(), through * 2);
        assert!(
            DiscoverySession::bind_persistent(&[selection()], b"bad:name", b"host", numbers)
                .is_err()
        );
        let mut reopened = fixture.open();
        assert_eq!(reopened.epoch(), 3);
        assert_eq!(reopened.allocate().unwrap(), through * 2 + 1);
    }

    #[test]
    fn outbound_ack_matches_exact_authorized_peer_and_original_number() {
        let mut session = text_session(&[2, 3], 100);
        let id = submitted(&mut session, 2, 0, true);
        assert_eq!(id.session, 1);
        assert_eq!(send_record(&session, id).packet_number(), 13);
        assert_eq!(
            send_record(&session, id).status(),
            SendStatus::WaitingForAck
        );
        enqueue(&mut session, ack_packet(3, 80, 13));
        enqueue(&mut session, ack_packet(2, 13, 80));
        let (mut ingress, bytes) = ack_packet(2, 81, 13);
        ingress.destination.set_ip(Ipv4Addr::new(192, 0, 2, 255));
        enqueue(&mut session, (ingress, bytes));
        session.poll(Duration::ZERO).unwrap();
        assert_eq!(
            send_record(&session, id).status(),
            SendStatus::WaitingForAck
        );
        enqueue(&mut session, ack_packet(2, 82, 13));
        enqueue(&mut session, ack_packet(2, 83, 13));
        session.poll(Duration::from_secs(1)).unwrap();
        assert_eq!(send_record(&session, id).status(), SendStatus::AckMatched);
        assert_eq!(session.transport.text_sent.len(), 1);
        assert!(session.text.as_ref().unwrap().inbox.is_empty());
        session.poll(Duration::from_secs(9)).unwrap();
        assert_eq!(session.transport.text_sent.len(), 1);
    }

    #[test]
    fn retries_reuse_bytes_and_numbers_without_catch_up() {
        let mut session = text_session(&[2], 100);
        let id = submitted(&mut session, 2, 0, true);
        let bytes = session.transport.text_sent[0].2.clone();
        session.poll(Duration::from_secs(1)).unwrap();
        assert_eq!(send_record(&session, id).attempts(), 1);
        session.poll(Duration::from_secs(4)).unwrap();
        assert_eq!(send_record(&session, id).attempts(), 2);
        session.poll(Duration::from_secs(4)).unwrap();
        assert_eq!(send_record(&session, id).attempts(), 2);
        session.poll(Duration::from_secs(6)).unwrap();
        assert_eq!(send_record(&session, id).attempts(), 3);
        assert_eq!(session.transport.text_sent.len(), 3);
        assert!(session.transport.text_sent.iter().all(|row| row.2 == bytes));
        session.poll(Duration::from_secs(8)).unwrap();
        assert_eq!(
            send_record(&session, id).status(),
            SendStatus::OutcomeUnknown
        );
        let next = submitted(&mut session, 2, 8, false);
        assert_eq!(send_record(&session, next).packet_number(), 13);
        assert_eq!(
            send_record(&session, next).status(),
            SendStatus::SentWithoutAck
        );
    }

    #[test]
    fn initial_sends_and_ack_share_tokens_without_skipped_wire_numbers() {
        let mut session = text_session(&[2], 100);
        assert!(
            session
                .submit_text(Duration::ZERO, &key(3), "fixture", true)
                .unwrap()
                .is_none()
        );
        assert_eq!(session.transport.preflights, 0);
        for _ in 0..4 {
            submitted(&mut session, 2, 0, false);
        }
        assert!(
            session
                .submit_text(Duration::ZERO, &key(2), "fixture", true)
                .unwrap()
                .is_none()
        );
        enqueue(&mut session, text_packet(2, 77, true));
        session.poll(Duration::ZERO).unwrap();
        assert_eq!(session.transport.text_sent.len(), 4);
        assert_eq!(session.text.as_ref().unwrap().inbox.len(), 1);
        let id = submitted(&mut session, 2, 1, false);
        assert_eq!(send_record(&session, id).packet_number(), 16);
        assert_eq!(id.sequence, 5);
    }

    #[test]
    fn bounded_retry_cursor_rotates_past_first_eight_candidates() {
        let mut session = text_session(&[2, 3, 4], 100);
        let mut ids = Vec::new();
        for n in 2..=4 {
            for _ in 0..4 {
                ids.push(submitted(&mut session, n, 0, true));
            }
        }
        let before = session.transport.preflights;
        session.poll(Duration::from_secs(2)).unwrap();
        assert_eq!(session.transport.preflights - before, 8);
        assert!(
            ids[..8]
                .iter()
                .all(|id| send_record(&session, *id).attempts() == 2)
        );
        assert!(
            ids[8..]
                .iter()
                .all(|id| send_record(&session, *id).attempts() == 1)
        );
        session.poll(Duration::from_secs(2)).unwrap();
        assert!(
            ids.iter()
                .all(|id| send_record(&session, *id).attempts() == 2)
        );
        assert_eq!(session.transport.text_sent.len(), 24);
    }

    #[test]
    fn limited_retry_does_not_reserve_attempt_and_deadline_wins_over_late_ack() {
        let mut session = text_session(&[2], 100);
        let id = submitted(&mut session, 2, 0, true);
        for _ in 0..4 {
            submitted(&mut session, 2, 2, false);
        }
        session.poll(Duration::from_secs(2)).unwrap();
        assert_eq!(send_record(&session, id).attempts(), 1);
        session.poll(Duration::from_secs(3)).unwrap();
        assert_eq!(send_record(&session, id).attempts(), 2);
        enqueue(&mut session, ack_packet(2, 80, 12));
        session.poll(Duration::from_secs(10)).unwrap();
        assert_eq!(
            send_record(&session, id).status(),
            SendStatus::OutcomeUnknown
        );
        assert_eq!(send_record(&session, id).attempts(), 2);
    }

    #[test]
    fn retry_and_ack_alternate_priority_under_shared_peer_budget() {
        let mut session = text_session(&[2], 100);
        let id = submitted(&mut session, 2, 0, true);
        for number in 1..=4 {
            enqueue(&mut session, text_packet(2, number, true));
        }
        session.poll(Duration::from_secs(2)).unwrap();
        assert_eq!(send_record(&session, id).attempts(), 2);
        assert_eq!(session.transport.text_sent.len(), 5);
        assert_eq!(
            session.transport.text_sent[0].2,
            session.transport.text_sent[1].2
        );
        for number in 5..=8 {
            enqueue(&mut session, text_packet(2, number, true));
        }
        session.poll(Duration::from_secs(4)).unwrap();
        assert_eq!(send_record(&session, id).attempts(), 2);
        assert_eq!(session.transport.text_sent.len(), 9);
        session.poll(Duration::from_secs(5)).unwrap();
        assert_eq!(send_record(&session, id).attempts(), 3);
    }

    #[test]
    fn revocation_and_indeterminate_io_preserve_terminal_results() {
        let mut session = text_session(&[2], 100);
        let id = submitted(&mut session, 2, 0, true);
        session.transport.snapshot.clear();
        session.poll(Duration::from_secs(2)).unwrap();
        assert_eq!(
            send_record(&session, id).status(),
            SendStatus::OutcomeUnknown
        );
        assert_eq!(session.transport.text_sent.len(), 1);
        session.abort();
        assert_eq!(
            session.text.as_ref().unwrap().closed_results,
            vec![(id, SendStatus::OutcomeUnknown)]
        );
        session.abort();
        assert_eq!(session.text.as_ref().unwrap().closed_results.len(), 1);

        let mut session = text_session(&[2], 100);
        let id = submitted(&mut session, 2, 0, true);
        session.transport.fail_text_send = true;
        assert!(session.poll(Duration::from_secs(2)).is_err());
        assert!(session.transport.revoked);
        assert_eq!(
            session.text.as_ref().unwrap().closed_results,
            vec![(id, SendStatus::OutcomeUnknown)]
        );
        assert_eq!(session.transport.text_sent.len(), 1);
    }

    #[test]
    fn text_batch_transfers_fifo_and_terminal_results_once() {
        let mut session = text_session(&[2], 100);
        let waiting = submitted(&mut session, 2, 0, true);
        let completed = submitted(&mut session, 2, 0, false);
        let batch = session.take_text_batch().unwrap();
        assert!(batch.received.is_empty());
        let expected = vec![(completed, SendStatus::SentWithoutAck)];
        assert_eq!(batch.completed, expected);
        let send = &session.text.as_ref().unwrap().send;
        assert!(send.record(waiting).is_some());

        enqueue(&mut session, text_packet(2, 77, false));
        enqueue(&mut session, text_packet(2, 77, false));
        enqueue(&mut session, text_packet(2, 78, false));
        session.poll(Duration::ZERO).unwrap();
        let batch = session.take_text_batch().unwrap();
        assert_eq!(
            batch
                .received
                .iter()
                .map(|item| item.packet_number)
                .collect::<Vec<_>>(),
            vec![77, 78]
        );
        assert!(batch.received.iter().all(|item| item.body == "fixture"));
        assert!(batch.completed.is_empty());

        let number = send_record(&session, waiting).packet_number();
        enqueue(&mut session, text_packet(2, 77, false));
        enqueue(&mut session, ack_packet(2, 80, number));
        session.poll(Duration::from_secs(1)).unwrap();
        let batch = session.take_text_batch().unwrap();
        assert!(batch.received.is_empty());
        assert_eq!(batch.completed, vec![(waiting, SendStatus::AckMatched)]);
        enqueue(&mut session, ack_packet(2, 81, number));
        session.poll(Duration::from_secs(2)).unwrap();
        let batch = session.take_text_batch().unwrap();
        assert!(batch.received.is_empty());
        assert!(batch.completed.is_empty());
    }

    #[test]
    fn text_batch_has_independent_limits_for_inbox_and_send_results() {
        let mut session = text_session(&[2], 100);
        let peer = key(2);
        let text = session.text.as_mut().unwrap();
        for number in 1..=MAX_TEXT_CONSUME_BATCH as u32 + 1 {
            let (ingress, bytes) = text_packet(2, number, false);
            assert_eq!(
                text.inbox
                    .receive(Duration::ZERO, ingress, Some(&peer), &bytes)
                    .unwrap()
                    .disposition,
                ReceiveDisposition::Accepted
            );
            text.send
                .enqueue(TextDraft {
                    peer: &peer,
                    packet_number: number,
                    sender_name: "local",
                    sender_host: "host",
                    encoding: TextEncoding::Ascii,
                    body: "fixture",
                    request_ack: true,
                })
                .unwrap();
        }
        text.send.invalidate_peer(&peer);
        let batch = session.take_text_batch().unwrap();
        assert_eq!(batch.received.len(), MAX_TEXT_CONSUME_BATCH);
        assert_eq!(batch.completed.len(), MAX_TEXT_CONSUME_BATCH);
        assert_eq!(batch.received[0].packet_number, 1);
        assert_eq!(batch.completed[0].0.sequence, 1);
        assert!(
            batch
                .completed
                .iter()
                .all(|(_, status)| *status == SendStatus::CancelledUnsent)
        );
        let remainder = session.take_text_batch().unwrap();
        assert_eq!(remainder.received.len(), 1);
        assert_eq!(
            remainder.received[0].packet_number,
            MAX_TEXT_CONSUME_BATCH as u32 + 1
        );
        assert_eq!(remainder.completed.len(), 1);
        assert_eq!(
            remainder.completed[0].0.sequence,
            MAX_TEXT_CONSUME_BATCH as u64 + 1
        );
        let empty = session.take_text_batch().unwrap();
        assert!(empty.received.is_empty());
        assert!(empty.completed.is_empty());
    }

    #[test]
    fn text_batch_is_unavailable_before_activation_or_after_termination() {
        let mut disabled = session();
        disabled.poll(Duration::ZERO).unwrap();
        assert!(disabled.take_text_batch().is_none());

        let fixture = JournalFixture::new();
        let mut pending = pending_session(&fixture);
        assert!(pending.take_text_batch().is_none());

        let mut active = text_session(&[2], 100);
        enqueue(&mut active, text_packet(2, 77, false));
        active.poll(Duration::ZERO).unwrap();
        active.abort();
        assert!(active.take_text_batch().is_none());
        assert!(active.text.as_ref().unwrap().inbox.is_empty());
    }

    fn queued_for_close(session: &mut Session<Fake>, peer: &PeerKey) -> MessageId {
        let packet_number = session.identity.numbers.text().unwrap();
        session
            .text
            .as_mut()
            .unwrap()
            .send
            .enqueue(TextDraft {
                peer,
                packet_number,
                sender_name: "local",
                sender_host: "host",
                encoding: TextEncoding::Ascii,
                body: "fixture",
                request_ack: true,
            })
            .unwrap()
    }

    #[test]
    fn closed_results_require_a_previously_activated_ended_session() {
        let mut disabled = session();
        assert!(disabled.take_closed_text_results().is_none());
        disabled.abort();
        assert!(disabled.take_closed_text_results().is_none());

        let fixture = JournalFixture::new();
        let mut pending = pending_session(&fixture);
        assert!(pending.take_closed_text_results().is_none());
        pending.abort();
        assert!(pending.take_closed_text_results().is_none());

        let mut active = text_session(&[2], 100);
        assert!(active.take_closed_text_results().is_none());
        active.abort();
        assert!(active.take_closed_text_results().unwrap().is_empty());
        assert!(active.take_text_batch().is_none());
    }

    #[test]
    fn graceful_close_preserves_only_unconsumed_send_terminals() {
        let mut session = text_session(&[2], 100);
        let consumed = submitted(&mut session, 2, 0, false);
        let expected = vec![(consumed, SendStatus::SentWithoutAck)];
        assert_eq!(session.take_text_batch().unwrap().completed, expected);
        let waiting = submitted(&mut session, 2, 0, true);
        let terminal = submitted(&mut session, 2, 0, false);
        enqueue(&mut session, text_packet(2, 77, false));
        session.poll(Duration::ZERO).unwrap();
        let queued = queued_for_close(&mut session, &key(2));
        assert_eq!(session.text.as_ref().unwrap().inbox.len(), 1);
        assert!(session.take_closed_text_results().is_none());

        session.stop(Duration::from_secs(1)).unwrap();
        assert!(session.transport.revoked);
        assert!(session.take_text_batch().is_none());
        let text = session.text.as_ref().unwrap();
        assert!(text.inbox.is_empty());
        assert!(text.send.is_empty());
        assert_eq!(text.policy.authorized_count(), 0);
        assert!(text.retry_cursor.is_none());
        assert!(!text.retry_first);
        assert!(session.last_poll.is_none());
        assert_eq!(
            session.take_closed_text_results().unwrap(),
            vec![
                (waiting, SendStatus::OutcomeUnknown),
                (terminal, SendStatus::SentWithoutAck),
                (queued, SendStatus::CancelledUnsent),
            ]
        );
        session.abort();
        assert!(session.take_closed_text_results().unwrap().is_empty());
    }

    #[test]
    fn closed_results_are_bounded_ordered_and_not_replayed_on_abort() {
        let mut session = text_session(&[2], 100);
        let peer = key(2);
        let mut expected = Vec::new();
        for _ in 0..=MAX_TEXT_CONSUME_BATCH {
            let id = queued_for_close(&mut session, &peer);
            expected.push((id, SendStatus::CancelledUnsent));
        }
        session.abort();
        let first = session.take_closed_text_results().unwrap();
        assert_eq!(first.as_slice(), &expected[..MAX_TEXT_CONSUME_BATCH]);
        assert_eq!(first.len(), MAX_TEXT_CONSUME_BATCH);
        session.abort();
        assert!(session.poll(Duration::from_secs(1)).is_err());
        let remainder = session.take_closed_text_results().unwrap();
        assert_eq!(remainder.as_slice(), &expected[MAX_TEXT_CONSUME_BATCH..]);
        assert!(session.take_closed_text_results().unwrap().is_empty());
        assert!(session.take_text_batch().is_none());
        assert!(session.transport.text_sent.is_empty());
    }

    #[test]
    fn failed_poll_or_exit_preserves_closed_results_without_new_wire_attempts() {
        for fail_exit in [false, true] {
            let mut session = text_session(&[2], 100);
            let id = submitted(&mut session, 2, 0, true);
            let queued = queued_for_close(&mut session, &key(2));
            if fail_exit {
                session.transport.fail_send = true;
                assert!(session.stop(Duration::from_secs(1)).is_err());
            } else {
                session.transport.fail_text_send = true;
                assert!(session.poll(Duration::from_secs(2)).is_err());
            }
            assert!(session.transport.revoked);
            let sent = session.transport.text_sent.len();
            assert_eq!(
                session.take_closed_text_results().unwrap(),
                vec![
                    (id, SendStatus::OutcomeUnknown),
                    (queued, SendStatus::CancelledUnsent)
                ]
            );
            session.stop(Duration::from_secs(3)).unwrap();
            assert!(session.take_closed_text_results().unwrap().is_empty());
            let result = session.submit_text(Duration::from_secs(3), &key(2), "fixture", true);
            assert!(result.is_err());
            assert_eq!(session.transport.text_sent.len(), sent);
        }
    }

    #[test]
    fn revoked_peer_in_live_session_exposes_only_send_terminals() {
        let mut session = text_session(&[2], 100);
        assert_eq!(session.text_authorized_count(), Some(1));
        let waiting = submitted(&mut session, 2, 0, true);
        enqueue(&mut session, text_packet(2, 77, false));
        session.poll(Duration::ZERO).unwrap();
        let queued = queued_for_close(&mut session, &key(2));
        session.transport.snapshot.clear();
        session.poll(Duration::from_secs(1)).unwrap();
        assert_eq!(session.text_authorized_count(), Some(0));
        assert!(session.take_closed_text_results().is_none());
        let batch = session.take_text_batch().unwrap();
        assert!(batch.received.is_empty());
        assert_eq!(
            batch.completed,
            vec![
                (waiting, SendStatus::OutcomeUnknown),
                (queued, SendStatus::CancelledUnsent)
            ]
        );
        session.abort();
        assert_eq!(session.text_authorized_count(), None);
        assert!(session.take_closed_text_results().unwrap().is_empty());
    }

    #[test]
    fn discovery_only_never_admits_text_or_acknowledges() {
        let mut session = session();
        assert_eq!(session.text_authorized_count(), None);
        enqueue(&mut session, packet());
        enqueue(&mut session, text_packet(2, 77, true));
        session.poll(Duration::ZERO).unwrap();
        assert_eq!(session.transport.sent.len(), 2);
        assert!(session.transport.text_sent.is_empty());
        assert_eq!(session.transport.preflights, 0);
        assert!(session.text.is_none());
    }

    #[test]
    fn text_dispatch_shares_numbers_and_suppresses_duplicates() {
        let mut session = text_session(&[2], 100);
        enqueue(&mut session, text_packet(2, 77, true));
        enqueue(&mut session, text_packet(2, 77, true));
        enqueue(&mut session, text_packet(2, 78, false));
        session.poll(Duration::ZERO).unwrap();
        assert_eq!(session.transport.text_sent.len(), 1);
        let (interface, destination, bytes) = &session.transport.text_sent[0];
        assert_eq!(*interface, selection());
        assert_eq!(*destination, key(2).endpoint);
        let ack = TextEnvelope::parse(bytes).unwrap();
        assert_eq!(ack.packet_number, 12);
        assert_eq!(
            ack.payload,
            TextPayload::Ack {
                original_packet_number: 77
            }
        );
        let inbox = &mut session.text.as_mut().unwrap().inbox;
        assert_eq!(inbox.pop().unwrap().packet_number, 77);
        assert_eq!(inbox.pop().unwrap().packet_number, 78);
        assert!(inbox.is_empty());
        enqueue(&mut session, text_packet(2, 77, true));
        session.poll(Duration::from_secs(1)).unwrap();
        assert_eq!(session.transport.text_sent.len(), 2);
        assert_eq!(
            TextEnvelope::parse(&session.transport.text_sent[1].2)
                .unwrap()
                .packet_number,
            13
        );
        assert!(session.text.as_ref().unwrap().inbox.is_empty());
        session.poll(Duration::from_secs(30)).unwrap();
        assert_eq!(
            DiscoveryEnvelope::parse(&session.transport.sent[2].1)
                .unwrap()
                .packet_number,
            14
        );
    }

    #[test]
    fn text_dispatch_rejects_wrong_scope_source_identity_and_malformed() {
        let mut session = text_session(&[2], 100);
        enqueue(&mut session, text_packet(3, 77, true));
        let (mut ingress, bytes) = text_packet(2, 77, true);
        ingress.interface_index += 1;
        enqueue(&mut session, (ingress, bytes.clone()));
        ingress = packet().0;
        ingress.destination.set_ip(Ipv4Addr::new(192, 0, 2, 255));
        enqueue(&mut session, (ingress, bytes));
        let (ingress, _) = packet();
        enqueue(
            &mut session,
            (ingress, b"1:77:other:host:288:fixture\0".to_vec()),
        );
        enqueue(
            &mut session,
            (ingress, b"1:77:remote:host:288:fixture".to_vec()),
        );
        enqueue(
            &mut session,
            (ingress, b"1:78:remote:host:33:77\0".to_vec()),
        );
        session.poll(Duration::ZERO).unwrap();
        assert!(session.text.as_ref().unwrap().inbox.is_empty());
        assert!(session.transport.text_sent.is_empty());
        assert_eq!(session.transport.preflights, 0);
        enqueue(&mut session, text_packet(2, 77, true));
        session.poll(Duration::ZERO).unwrap();
        assert_eq!(
            TextEnvelope::parse(&session.transport.text_sent[0].2)
                .unwrap()
                .packet_number,
            12
        );
    }

    #[test]
    fn text_ack_poll_and_peer_budgets_do_not_allocate_for_dropped_decisions() {
        let mut session = text_session(&[2, 3, 4], 100);
        for n in 2..=4 {
            for number in 1..=5 {
                enqueue(&mut session, text_packet(n, number, true));
            }
        }
        session.poll(Duration::ZERO).unwrap();
        assert_eq!(session.text.as_ref().unwrap().inbox.len(), 15);
        assert_eq!(session.transport.text_sent.len(), MAX_ACKS_PER_POLL);
        for (i, (_, _, bytes)) in session.transport.text_sent.iter().enumerate() {
            assert_eq!(
                TextEnvelope::parse(bytes).unwrap().packet_number,
                14 + u32::try_from(i).unwrap()
            );
        }
        enqueue(&mut session, text_packet(4, 6, true));
        session.poll(Duration::ZERO).unwrap();
        assert_eq!(
            TextEnvelope::parse(&session.transport.text_sent[8].2)
                .unwrap()
                .packet_number,
            22
        );
    }

    #[test]
    fn full_inbox_and_shared_receive_budget_suppress_ack() {
        let mut session = text_session(&[2], 100);
        for number in 1..=65 {
            enqueue(&mut session, text_packet(2, number, false));
        }
        let before = session.transport.attempts;
        session.poll(Duration::ZERO).unwrap();
        assert_eq!(session.transport.attempts - before, MAX_RECEIVE_ATTEMPTS);
        session.poll(Duration::ZERO).unwrap();
        assert_eq!(session.text.as_ref().unwrap().inbox.len(), 64);
        enqueue(&mut session, text_packet(2, 66, true));
        session.poll(Duration::ZERO).unwrap();
        assert!(session.transport.text_sent.is_empty());
        assert_eq!(session.transport.preflights, 0);
        assert_eq!(
            session
                .text
                .as_mut()
                .unwrap()
                .inbox
                .pop()
                .unwrap()
                .packet_number,
            1
        );
        enqueue(&mut session, text_packet(2, 66, true));
        session.poll(Duration::ZERO).unwrap();
        assert_eq!(
            TextEnvelope::parse(&session.transport.text_sent[0].2)
                .unwrap()
                .packet_number,
            12
        );
        assert_eq!(session.text.as_ref().unwrap().inbox.len(), 64);
    }

    #[test]
    fn stale_peer_and_snapshot_change_revoke_queued_text_without_regrant() {
        let mut session = text_session(&[2], 100);
        enqueue(&mut session, text_packet(2, 77, true));
        session.poll(Duration::ZERO).unwrap();
        enqueue(&mut session, packet());
        enqueue(&mut session, text_packet(2, 78, true));
        session.poll(Duration::from_secs(60)).unwrap();
        assert_eq!(session.text.as_ref().unwrap().policy.authorized_count(), 0);
        assert!(session.text.as_ref().unwrap().inbox.is_empty());
        assert_eq!(session.transport.text_sent.len(), 1);

        let mut session = text_session(&[2], 100);
        enqueue(&mut session, text_packet(2, 77, true));
        session.poll(Duration::ZERO).unwrap();
        session.transport.snapshot.clear();
        session.poll(Duration::from_secs(1)).unwrap();
        session.transport.snapshot.push(InterfaceAddress {
            selection: selection(),
            up: true,
            broadcast_capable: true,
        });
        enqueue(&mut session, text_packet(2, 78, true));
        session.poll(Duration::from_secs(2)).unwrap();
        assert!(session.text.as_ref().unwrap().inbox.is_empty());
        assert_eq!(session.transport.text_sent.len(), 1);
    }

    #[test]
    fn text_preflight_send_and_number_exhaustion_are_terminal() {
        for (last, fail_preflight, fail_text_send) in
            [(100, true, false), (100, false, true), (11, false, false)]
        {
            let mut session = text_session(&[2], last);
            session.transport.fail_preflight = fail_preflight;
            session.transport.fail_text_send = fail_text_send;
            enqueue(&mut session, text_packet(2, 77, true));
            assert!(session.poll(Duration::ZERO).is_err());
            assert!(session.transport.revoked);
            assert!(session.scheduler.is_none());
            assert!(session.text.as_ref().unwrap().inbox.is_empty());
            assert_eq!(session.text.as_ref().unwrap().policy.authorized_count(), 0);
            assert!(session.transport.text_sent.is_empty());
            assert!(session.stop(Duration::ZERO).unwrap().is_empty());
            assert_eq!(session.transport.sent.len(), 2);
        }
    }

    #[test]
    fn announce_reply_duplicate_expire_and_stop() {
        let mut session = session();
        session.transport.queue.push_back(Ok(Some(packet())));
        session.transport.queue.push_back(Ok(Some(packet())));
        let changes = session.poll(Duration::ZERO).unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].kind, ChangeKind::Discovered);
        assert_eq!(session.transport.sent.len(), 2);
        assert_eq!(session.transport.sent[0].0.mode, DiscoveryMode::Entry);
        assert_eq!(session.transport.sent[1].0.mode, DiscoveryMode::AnswerEntry);
        assert_eq!(session.transport.sent[1].0.destination, packet().0.source);
        assert_eq!(
            DiscoveryEnvelope::parse(&session.transport.sent[1].1)
                .unwrap()
                .packet_number,
            11
        );
        session.poll(Duration::from_secs(29)).unwrap();
        assert_eq!(session.transport.sent.len(), 2);
        let changes = session.poll(Duration::from_secs(60)).unwrap();
        assert_eq!(session.transport.sent.len(), 3);
        assert_eq!(changes[0].kind, ChangeKind::Stale);
        let changes = session.stop(Duration::from_secs(61)).unwrap();
        assert_eq!(changes[0].kind, ChangeKind::Forgotten);
        assert_eq!(session.transport.sent[3].0.mode, DiscoveryMode::Exit);
        assert!(session.transport.revoked);
        assert!(session.scheduler.is_none());
        assert!(session.stop(Duration::from_secs(62)).unwrap().is_empty());
        assert!(session.poll(Duration::from_secs(62)).is_err());
        assert_eq!(session.transport.sent.len(), 4);
    }

    #[test]
    fn receive_budget_and_malformed_are_nonterminal() {
        let mut session = session();
        for _ in 0..MAX_RECEIVE_ATTEMPTS {
            session.transport.queue.push_back(Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "synthetic bad metadata",
            )));
        }
        session.transport.queue.push_back(Ok(Some(packet())));
        assert!(session.poll(Duration::ZERO).unwrap().is_empty());
        assert_eq!(session.transport.attempts, MAX_RECEIVE_ATTEMPTS);
        assert!(!session.transport.revoked);
        assert_eq!(session.poll(Duration::ZERO).unwrap().len(), 1);
    }

    #[test]
    fn receive_failure_invalidates_peers_without_exit() {
        let mut session = session();
        session.transport.queue.push_back(Ok(Some(packet())));
        session.poll(Duration::ZERO).unwrap();
        session
            .transport
            .queue
            .push_back(Err(io::Error::other("synthetic native failure")));
        assert!(session.poll(Duration::from_secs(1)).is_err());
        assert!(session.scheduler.is_none());
        assert!(session.transport.revoked);
        assert_eq!(session.transport.sent.len(), 2);
    }

    #[test]
    fn send_failure_and_clock_regression_are_terminal() {
        let mut first = session();
        first.transport.fail_send = true;
        assert!(first.poll(Duration::ZERO).is_err());
        assert!(first.scheduler.is_none());
        assert!(first.transport.revoked);

        let mut second = session();
        second.poll(Duration::from_secs(1)).unwrap();
        assert!(second.poll(Duration::ZERO).is_err());
        assert!(second.transport.revoked);
        assert_eq!(second.transport.sent.len(), 1);

        let mut third = session();
        third.poll(Duration::ZERO).unwrap();
        third.transport.fail_send = true;
        assert!(third.stop(Duration::ZERO).is_err());
        assert!(third.scheduler.is_none());
        assert!(third.transport.revoked);
    }

    #[test]
    fn abort_and_sequence_exhaustion_do_not_send_exit() {
        let mut first = session();
        first.abort();
        assert!(first.transport.sent.is_empty());
        assert!(first.scheduler.is_none());

        let mut second = session();
        second.identity.numbers = Numbers::Legacy(DiscoveryNumbers::new(u64::MAX - 1).unwrap());
        second.poll(Duration::ZERO).unwrap();
        assert!(second.poll(Duration::from_secs(30)).is_err());
        assert!(second.transport.revoked);
        assert_eq!(second.transport.sent.len(), 1);
    }

    #[cfg(target_os = "linux")]
    fn require_native_text_lab() {
        let expected = std::env::var("LANLINK_D2_NETNS").unwrap();
        let host = std::env::var("LANLINK_D2_HOST_NETNS").unwrap();
        let current = std::fs::read_link("/proc/self/ns/net").unwrap();
        assert_ne!(expected, host);
        assert_eq!(current.to_str(), Some(expected.as_str()));
        let routes = std::fs::read_to_string("/proc/net/route").unwrap();
        assert!(
            !routes
                .lines()
                .skip(1)
                .any(|row| row.split_whitespace().nth(1) == Some("00000000"))
        );
    }

    #[cfg(target_os = "windows")]
    fn require_native_text_lab() {
        assert!(
            matches!(
                std::env::var("LANLINK_D2_WINDOWS_PRIVATE_LAB").as_deref(),
                Ok("confirmed-three-private-guests")
            ),
            "D2c explicit Windows private lab confirmation required"
        );
        // Independent route/forwarding check before native bind. The Python
        // controller checks the complete IPv4 inventory; only the operator
        // can attest the actual hypervisor switch and NIC attachment layout.
        let mut child = std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "$ErrorActionPreference='Stop'; if (@(Get-NetRoute | Where-Object { $_.DestinationPrefix -in @('0.0.0.0/0','::/0') }).Count -gt 0 -or @(Get-NetIPInterface | Where-Object { $_.Forwarding -eq 'Enabled' }).Count -gt 0) { exit 1 }; exit 0",
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("D2c route inventory unavailable");
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        loop {
            if let Some(status) = child.try_wait().expect("D2c route inventory failed") {
                assert!(status.success(), "D2c private route guard failed");
                break;
            }
            if std::time::Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("D2c route inventory deadline");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    // Shared fixture setup. Actual discovery and native authorization are
    // required before the private test owner can grant text access.
    fn native_text_fixture() -> (
        Session<NativeUdp>,
        InterfaceSelection,
        PeerKey,
        std::time::Instant,
    ) {
        use std::time::Instant;

        require_native_text_lab();
        let rows = crate::snapshot().unwrap();
        let mut addresses: Vec<_> = rows
            .iter()
            .map(|row| row.interface.selection.address)
            .collect();
        addresses.sort();
        assert!(
            addresses
                == [
                    Ipv4Addr::LOCALHOST,
                    Ipv4Addr::new(192, 0, 2, 1),
                    Ipv4Addr::new(198, 51, 100, 1),
                ],
            "unexpected private lab IPv4 inventory"
        );
        let selected = rows
            .iter()
            .find(|row| row.interface.selection.address == Ipv4Addr::new(192, 0, 2, 1))
            .unwrap()
            .interface
            .selection;
        let excluded = rows
            .iter()
            .find(|row| row.interface.selection.address == Ipv4Addr::new(198, 51, 100, 1))
            .unwrap()
            .interface
            .selection;
        assert_eq!(selected.prefix, 24);
        assert_eq!(excluded.prefix, 24);
        assert_ne!(selected.index, excluded.index);

        let native = NativeUdp::bind(selected).unwrap();
        let scope = native.scheduler_scope();
        let mut identity = Identity::new(b"fixture", b"host", 100).unwrap();
        let numbers = SharedPacketNumbers::new(1, 100, 1000).unwrap();
        let epoch = numbers.epoch();
        identity.numbers = Numbers::Shared(numbers);
        let mut session = Session::new(native, scope, identity).unwrap();
        let peer = PeerKey {
            interface_scope: selected.index,
            endpoint: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 2), DISCOVERY_PORT),
            sender_name: b"allowed".to_vec(),
            sender_host: b"host".to_vec(),
        };
        let start = Instant::now();
        loop {
            let now = start.elapsed();
            session.poll(now).unwrap();
            if session
                .scheduler
                .as_ref()
                .unwrap()
                .peers()
                .is_online_at(&peer, now)
            {
                break;
            }
            assert!(now < Duration::from_secs(3), "private discovery deadline");
            std::thread::sleep(Duration::from_millis(10));
        }
        let now = start.elapsed();
        let snapshot = session.transport.text_snapshot().unwrap();
        let policy = TextPolicy::new(
            now,
            &snapshot,
            selected,
            std::slice::from_ref(&peer),
            session.scheduler.as_ref().unwrap().peers(),
        )
        .unwrap();
        session.text = Some(TextReceiver {
            consumer: None,
            selection: selected,
            policy,
            inbox: TextInbox::new(ReceivePolicy::default()).unwrap(),
            epoch,
            send: SendState::new(epoch).unwrap(),
            retry_cursor: None,
            retry_first: false,
            closed_results: Vec::new(),
        });
        (session, selected, peer, start)
    }

    // These unit-binary fixtures are intentionally excluded from ordinary
    // cargo test; the platform wrappers require an explicitly isolated lab.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires private D2a Linux namespace fixture"]
    fn native_text_session_roundtrip_in_private_namespace() {
        native_text_roundtrip();
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "requires explicit D2c Windows private three-guest lab"]
    fn native_text_session_roundtrip_in_private_windows_lab() {
        native_text_roundtrip();
    }

    fn native_text_roundtrip() {
        use std::time::Instant;

        let (mut session, selected, peer, start) = native_text_fixture();
        let epoch = session.text.as_ref().unwrap().epoch;
        let id = session
            .submit_text(start.elapsed(), &peer, "synthetic", true)
            .unwrap()
            .unwrap();
        assert_eq!(id.session, epoch);
        let submitted = Instant::now();
        let mut settled = None;
        loop {
            session.poll(start.elapsed()).unwrap();
            let text = session.text.as_ref().unwrap();
            let record = text.send.record(id).unwrap();
            if record.status() == SendStatus::AckMatched && !text.inbox.is_empty() {
                let first = *settled.get_or_insert_with(Instant::now);
                if first.elapsed() >= Duration::from_millis(600) {
                    assert_eq!(record.attempts(), 2);
                    assert_eq!(record.packet_number(), 102);
                    assert_eq!(text.inbox.len(), 1);
                    break;
                }
            }
            assert!(
                submitted.elapsed() < Duration::from_secs(7),
                "private exchange deadline"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let received = session.text.as_mut().unwrap().inbox.pop().unwrap();
        assert_eq!(received.peer, peer);
        assert_eq!(received.packet_number, 201);
        assert_eq!(received.body, "peer-fixture");
        assert_eq!(session.scheduler.as_ref().unwrap().peers().peers().len(), 1);
        session.abort();
        assert!(session.scheduler.is_none());
        assert!(session.transport.is_revoked());
        assert_eq!(
            session.text.as_ref().unwrap().closed_results,
            vec![(id, SendStatus::AckMatched)]
        );
        let _replacement = NativeUdp::bind(selected).unwrap();
        println!("[PASS] D2a NativeUdp session ACK retry duplicate and port release");
    }

    fn native_wait(
        session: &mut Session<NativeUdp>,
        start: std::time::Instant,
        limit: Duration,
        condition: impl Fn(&Session<NativeUdp>) -> bool,
    ) {
        let deadline = std::time::Instant::now() + limit;
        loop {
            session.poll(start.elapsed()).unwrap();
            if condition(session) {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "private fault exchange deadline"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires private D2b Linux namespace fixture"]
    fn native_text_session_faults_in_private_namespace() {
        native_text_faults();
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "requires explicit D2c Windows private three-guest lab"]
    fn native_text_session_faults_in_private_windows_lab() {
        native_text_faults();
    }

    fn native_text_faults() {
        use lanlink_core::text_receive::INBOX_CAPACITY;

        let (mut session, selected, peer, start) = native_text_fixture();
        let lost = session
            .submit_text(start.elapsed(), &peer, "timeout", true)
            .unwrap()
            .unwrap();
        let barrier = session
            .submit_text(start.elapsed(), &peer, "barrier", true)
            .unwrap()
            .unwrap();
        // The peer sends 64 distinct no-ACK messages in intentionally
        // descending-first order, then an overflow request and barrier ACK.
        native_wait(&mut session, start, Duration::from_secs(3), |s| {
            let text = s.text.as_ref().unwrap();
            text.inbox.len() == INBOX_CAPACITY
                && text.send.record(barrier).unwrap().status() == SendStatus::AckMatched
        });
        {
            let text = session.text.as_mut().unwrap();
            let first = text.inbox.pop().unwrap();
            assert_eq!(first.peer, peer);
            assert_eq!(first.packet_number, 301);
            assert_eq!(first.body, "batch");
        }
        // This actual datagram tells the peer that one queue slot is free.
        let released = session
            .submit_text(start.elapsed(), &peer, "released", false)
            .unwrap()
            .unwrap();
        native_wait(&mut session, start, Duration::from_secs(3), |s| {
            s.text.as_ref().unwrap().inbox.len() == INBOX_CAPACITY
        });
        {
            let text = session.text.as_mut().unwrap();
            for number in std::iter::once(300).chain(302..=364) {
                let message = text.inbox.pop().unwrap();
                assert_eq!(message.peer, peer);
                assert_eq!(message.packet_number, number);
                assert_eq!(
                    message.body,
                    if number == 364 { "overflow" } else { "batch" }
                );
            }
            assert!(text.inbox.is_empty());
        }
        native_wait(&mut session, start, Duration::from_secs(10), |s| {
            s.text.as_ref().unwrap().send.record(lost).unwrap().status()
                == SendStatus::OutcomeUnknown
        });
        assert_eq!(
            session
                .text
                .as_ref()
                .unwrap()
                .send
                .record(lost)
                .unwrap()
                .attempts(),
            3
        );
        let timed_out = session
            .submit_text(start.elapsed(), &peer, "timed-out", false)
            .unwrap()
            .unwrap();
        // Peer sends the real late ACK followed by a no-ACK witness message.
        native_wait(&mut session, start, Duration::from_secs(3), |s| {
            s.text.as_ref().unwrap().inbox.len() == 1
        });
        assert_eq!(
            session
                .text
                .as_ref()
                .unwrap()
                .send
                .record(lost)
                .unwrap()
                .status(),
            SendStatus::OutcomeUnknown
        );
        // Leave the witness queued: peer EXIT must discard it and terminate
        // the pending outbound record; rediscovery must not restore the grant.
        let revoked = session
            .submit_text(start.elapsed(), &peer, "revoke", true)
            .unwrap()
            .unwrap();
        native_wait(&mut session, start, Duration::from_secs(3), |s| {
            let text = s.text.as_ref().unwrap();
            !text.policy.has_grant(&peer)
                && s.scheduler
                    .as_ref()
                    .unwrap()
                    .peers()
                    .is_online_at(&peer, start.elapsed())
        });
        let quiet_until = std::time::Instant::now() + Duration::from_millis(2300);
        while std::time::Instant::now() < quiet_until {
            session.poll(start.elapsed()).unwrap();
            let text = session.text.as_ref().unwrap();
            assert!(text.inbox.is_empty());
            assert!(!text.policy.has_grant(&peer));
            let record = text.send.record(revoked).unwrap();
            assert_eq!(record.status(), SendStatus::OutcomeUnknown);
            assert_eq!(record.attempts(), 1);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            session
                .submit_text(start.elapsed(), &peer, "denied", true)
                .unwrap()
                .is_none()
        );
        assert_eq!(session.scheduler.as_ref().unwrap().peers().peers().len(), 1);
        session.abort();
        assert!(session.transport.is_revoked());
        assert!(session.scheduler.is_none());
        assert_eq!(
            session.text.as_ref().unwrap().closed_results,
            vec![
                (lost, SendStatus::OutcomeUnknown),
                (barrier, SendStatus::AckMatched),
                (released, SendStatus::SentWithoutAck),
                (timed_out, SendStatus::SentWithoutAck),
                (revoked, SendStatus::OutcomeUnknown),
            ]
        );
        let _replacement = NativeUdp::bind(selected).unwrap();
        println!("[PASS] D2b NativeUdp queue overflow late ACK and peer revocation");
    }

    #[test]
    fn public_constructor_rejects_invalid_inputs_before_network() {
        let selected = selection();
        assert!(DiscoverySession::bind(&[], b"local", b"host", 1).is_err());
        assert!(DiscoverySession::bind(&[selected, selected], b"local", b"host", 1).is_err());
        assert!(DiscoverySession::bind(&[selected], b"bad:name", b"host", 1).is_err());
        assert!(DiscoverySession::bind(&[selected], b"local", b"host", u64::MAX).is_err());
    }
}
