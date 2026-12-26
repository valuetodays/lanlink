//! P03.02B/C: pure outbound text state, bounded retries and ACK matching.
//! A matching legacy ACK is an unauthenticated claim, not proof of delivery.

use crate::ipmsg_discovery::valid_name;
use crate::ipmsg_text::{TextEncoding, TextEnvelope, TextError, TextPayload};
use crate::peer_table::{PeerKey, valid_source};
use std::collections::BTreeMap;
use std::net::SocketAddrV4;
use std::time::Duration;

/// Bounds include terminal records until the owner consumes them.
pub const MAX_SEND_RECORDS: usize = 1024;
pub const MAX_SEND_RECORDS_PER_PEER: usize = 64;
pub const MAX_ATTEMPTS: u8 = 3;
pub const RETRY_INTERVAL: Duration = Duration::from_secs(2);
pub const SEND_DEADLINE: Duration = Duration::from_secs(10);

/// Owner-assigned session epoch plus a local, monotonically allocated sequence.
/// This is not the IP Messenger packet number and is never encoded on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct MessageId {
    pub session: u64,
    pub sequence: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendStatus {
    Queued,
    Submitting,
    WaitingForAck,
    AckMatched,
    SentWithoutAck,
    LocalFailure,
    ExpiredUnsent,
    CancelledUnsent,
    OutcomeUnknown,
}

impl SendStatus {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::AckMatched
                | Self::SentWithoutAck
                | Self::LocalFailure
                | Self::ExpiredUnsent
                | Self::CancelledUnsent
                | Self::OutcomeUnknown
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalSendResult {
    Submitted,
    /// Only use when the owner knows the packet was not submitted.
    NotSubmitted,
    /// The owner cannot establish whether the datagram was submitted.
    Indeterminate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendError {
    InvalidSession,
    Closed,
    InvalidPeer,
    InvalidEnvelope(TextError),
    PacketNumberNotIncreasing,
    SequenceExhausted,
    CapacityReached,
    UnknownMessage,
    InvalidTransition,
    Unauthorized,
    TooEarly,
    AttemptsExhausted,
    InvalidAttempt,
    ClockRegressed,
    PeerCapacityReached,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AckOutcome {
    StaleSession,
    Unauthorized,
    Malformed(TextError),
    NotAck,
    Unmatched,
    NotWaiting,
    Matched(MessageId),
    AlreadyMatched(MessageId),
}

/// A reservation for exactly one local submission; never encoded on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttemptToken {
    id: MessageId,
    number: u8,
}

impl AttemptToken {
    pub fn id(self) -> MessageId {
        self.id
    }

    pub fn number(self) -> u8 {
        self.number
    }
}

/// The owner must independently authorize the destination in the current
/// scope/session and reserve its packet number in the shared wire namespace.
/// Discovery alone does not authorize text. Do not log the draft or bytes.
pub struct TextDraft<'a> {
    pub peer: &'a PeerKey,
    pub packet_number: u32,
    pub sender_name: &'a str,
    pub sender_host: &'a str,
    pub encoding: TextEncoding,
    pub body: &'a str,
    pub request_ack: bool,
}

/// Immutable wire bytes and destination retained for subsequent integration.
/// No Debug implementation: the datagram contains private message text.
pub struct SendRecord {
    peer: PeerKey,
    packet_number: u32,
    datagram: Vec<u8>,
    request_ack: bool,
    status: SendStatus,
    enqueued_at: Duration,
    last_attempt: Option<Duration>,
    attempts: u8,
    submitted: bool,
}

impl SendRecord {
    pub fn peer(&self) -> &PeerKey {
        &self.peer
    }

    pub fn packet_number(&self) -> u32 {
        self.packet_number
    }

    pub fn datagram(&self) -> &[u8] {
        &self.datagram
    }

    pub fn status(&self) -> SendStatus {
        self.status
    }

    pub fn attempts(&self) -> u8 {
        self.attempts
    }
}

/// One owner, one nonzero epoch. The owner must not reuse epochs, and must
/// avoid reusing wire packet numbers while old ACKs could still arrive.
/// The wire format has no epoch; identical delayed wire ACKs cannot be
/// distinguished if a number is reused in a later session.
pub struct SendState {
    session: u64,
    next_sequence: Option<u64>,
    last_packet: Option<u32>,
    records: BTreeMap<MessageId, SendRecord>,
    closed: bool,
    now: Duration,
}

fn valid_identity(name: &[u8]) -> bool {
    valid_name(name)
        && std::str::from_utf8(name).is_ok_and(|name| !name.chars().any(char::is_control))
}

impl SendState {
    pub fn new(session: u64) -> Result<Self, SendError> {
        if session == 0 {
            return Err(SendError::InvalidSession);
        }
        Ok(Self {
            session,
            next_sequence: Some(1),
            last_packet: None,
            records: BTreeMap::new(),
            closed: false,
            now: Duration::ZERO,
        })
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    pub fn record(&self, id: MessageId) -> Option<&SendRecord> {
        self.records.get(&id)
    }

    /// Capacity check before the owner reserves a new wire number.
    pub fn check_capacity(&self, peer: &PeerKey) -> Result<(), SendError> {
        if self.closed {
            return Err(SendError::Closed);
        }
        if self.records.len() >= MAX_SEND_RECORDS {
            return Err(SendError::CapacityReached);
        }
        if self
            .records
            .values()
            .filter(|record| &record.peer == peer)
            .count()
            >= MAX_SEND_RECORDS_PER_PEER
        {
            return Err(SendError::PeerCapacityReached);
        }
        self.next_sequence.ok_or(SendError::SequenceExhausted)?;
        Ok(())
    }

    /// Snapshot of ready IDs in stable sequence order after advance().
    /// The owner must still recheck authorization and reserve each attempt.
    pub fn ready_ids(&self) -> Vec<MessageId> {
        if self.closed {
            return Vec::new();
        }
        self.records
            .iter()
            .filter(|(_, record)| {
                record.status == SendStatus::Queued
                    || (record.status == SendStatus::WaitingForAck
                        && record.attempts < MAX_ATTEMPTS
                        && record
                            .last_attempt
                            .is_some_and(|last| self.now - last >= RETRY_INTERVAL))
            })
            .map(|(id, _)| *id)
            .collect()
    }

    /// Validate before consuming a local ID or storing any data. Packet
    /// numbers can have gaps but must strictly increase, even after removal.
    /// Exhaustion at u32::MAX never silently wraps to an old number.
    pub fn enqueue(&mut self, draft: TextDraft<'_>) -> Result<MessageId, SendError> {
        if self.closed {
            return Err(SendError::Closed);
        }
        if draft.peer.interface_scope == 0
            || !valid_source(draft.peer.endpoint)
            || !valid_identity(&draft.peer.sender_name)
            || !valid_identity(&draft.peer.sender_host)
        {
            return Err(SendError::InvalidPeer);
        }
        if self
            .last_packet
            .is_some_and(|last| draft.packet_number <= last)
        {
            return Err(SendError::PacketNumberNotIncreasing);
        }
        self.check_capacity(draft.peer)?;
        let sequence = self.next_sequence.ok_or(SendError::SequenceExhausted)?;
        let datagram = TextEnvelope {
            packet_number: draft.packet_number,
            sender_name: draft.sender_name,
            sender_host: draft.sender_host,
            encoding: draft.encoding,
            payload: TextPayload::Message {
                body: draft.body,
                request_ack: draft.request_ack,
            },
        }
        .encode()
        .map_err(SendError::InvalidEnvelope)?;
        let id = MessageId {
            session: self.session,
            sequence,
        };
        self.records.insert(
            id,
            SendRecord {
                peer: draft.peer.clone(),
                packet_number: draft.packet_number,
                datagram,
                request_ack: draft.request_ack,
                status: SendStatus::Queued,
                enqueued_at: self.now,
                last_attempt: None,
                attempts: 0,
                submitted: false,
            },
        );
        self.next_sequence = sequence.checked_add(1);
        self.last_packet = Some(draft.packet_number);
        Ok(id)
    }

    /// Advance the owner's monotonic clock before every dispatch or inbound event.
    /// Exact deadline wins over an ACK at that boundary. No catch-up attempts.
    /// Returns newly terminal records; terminal data is retained until consumed.
    pub fn advance(&mut self, now: Duration) -> Result<Vec<(MessageId, SendStatus)>, SendError> {
        if now < self.now {
            return Err(SendError::ClockRegressed);
        }
        self.now = now;
        let mut expired = Vec::new();
        for (id, record) in &mut self.records {
            if record.status.is_terminal() {
                continue;
            }
            let deadline = now - record.enqueued_at >= SEND_DEADLINE;
            let exhausted = record.status == SendStatus::WaitingForAck
                && record.attempts >= MAX_ATTEMPTS
                && record
                    .last_attempt
                    .is_some_and(|last| now - last >= RETRY_INTERVAL);
            if deadline || exhausted {
                record.status = if record.status == SendStatus::Queued {
                    SendStatus::ExpiredUnsent
                } else {
                    SendStatus::OutcomeUnknown
                };
                expired.push((*id, record.status));
            }
        }
        Ok(expired)
    }

    /// Reserve one submission after independently rechecking current authorization.
    /// The owner must dispatch at most once per token and use the immutable bytes.
    pub fn begin_attempt(
        &mut self,
        id: MessageId,
        authorized_peer: Option<&PeerKey>,
    ) -> Result<AttemptToken, SendError> {
        if self.closed {
            return Err(SendError::Closed);
        }
        let record = self.records.get_mut(&id).ok_or(SendError::UnknownMessage)?;
        if authorized_peer != Some(&record.peer) {
            return Err(SendError::Unauthorized);
        }
        if !matches!(
            record.status,
            SendStatus::Queued | SendStatus::WaitingForAck
        ) {
            return Err(SendError::InvalidTransition);
        }
        if record.attempts >= MAX_ATTEMPTS {
            return Err(SendError::AttemptsExhausted);
        }
        if record
            .last_attempt
            .is_some_and(|last| self.now - last < RETRY_INTERVAL)
        {
            return Err(SendError::TooEarly);
        }
        record.attempts += 1;
        record.last_attempt = Some(self.now);
        record.status = SendStatus::Submitting;
        Ok(AttemptToken {
            id,
            number: record.attempts,
        })
    }

    /// Record the result before dispatching ACKs for the initial submission.
    /// A stale token or a terminal record must never overwrite a newer result.
    pub fn record_attempt_result(
        &mut self,
        token: AttemptToken,
        result: LocalSendResult,
    ) -> Result<SendStatus, SendError> {
        if self.closed {
            return Err(SendError::Closed);
        }
        let record = self
            .records
            .get_mut(&token.id)
            .ok_or(SendError::UnknownMessage)?;
        if record.status != SendStatus::Submitting || record.attempts != token.number {
            return Err(SendError::InvalidAttempt);
        }
        record.status = match result {
            LocalSendResult::Indeterminate => SendStatus::OutcomeUnknown,
            LocalSendResult::NotSubmitted if record.submitted => SendStatus::WaitingForAck,
            LocalSendResult::NotSubmitted => SendStatus::LocalFailure,
            LocalSendResult::Submitted => {
                record.submitted = true;
                if record.request_ack {
                    SendStatus::WaitingForAck
                } else {
                    SendStatus::SentWithoutAck
                }
            }
        };
        Ok(record.status)
    }

    #[cfg(test)]
    fn record_local_result(
        &mut self,
        id: MessageId,
        result: LocalSendResult,
    ) -> Result<SendStatus, SendError> {
        let peer = self
            .record(id)
            .ok_or(SendError::UnknownMessage)?
            .peer
            .clone();
        let token = self.begin_attempt(id, Some(&peer))?;
        self.record_attempt_result(token, result)
    }

    /// The epoch and actual ingress metadata come from the owner, not the
    /// wire. Authorization must be independently current, exact and unicast.
    /// Match the ACK extension number, not the ACK envelope's own number.
    pub fn receive_ack(
        &mut self,
        session: u64,
        scope: u32,
        endpoint: SocketAddrV4,
        authorized_peer: Option<&PeerKey>,
        datagram: &[u8],
    ) -> AckOutcome {
        if self.closed || session != self.session {
            return AckOutcome::StaleSession;
        }
        let Some(peer) = authorized_peer else {
            return AckOutcome::Unauthorized;
        };
        if scope == 0
            || !valid_source(endpoint)
            || peer.interface_scope != scope
            || peer.endpoint != endpoint
        {
            return AckOutcome::Unauthorized;
        }
        let envelope = match TextEnvelope::parse(datagram) {
            Ok(envelope) => envelope,
            Err(error) => {
                return AckOutcome::Malformed(error);
            }
        };
        if peer.sender_name != envelope.sender_name.as_bytes()
            || peer.sender_host != envelope.sender_host.as_bytes()
        {
            return AckOutcome::Unauthorized;
        }
        let TextPayload::Ack {
            original_packet_number,
        } = envelope.payload
        else {
            return AckOutcome::NotAck;
        };
        let Some((id, record)) = self.records.iter_mut().find(|(_, record)| {
            record.packet_number == original_packet_number && &record.peer == peer
        }) else {
            return AckOutcome::Unmatched;
        };
        match record.status {
            SendStatus::WaitingForAck | SendStatus::Submitting if record.submitted => {
                record.status = SendStatus::AckMatched;
                AckOutcome::Matched(*id)
            }
            SendStatus::AckMatched => AckOutcome::AlreadyMatched(*id),
            _ => AckOutcome::NotWaiting,
        }
    }

    /// After consuming a terminal result the owner can free its record.
    /// No pending message is evicted, and released packet numbers stay spent.
    pub fn remove_terminal(&mut self, id: MessageId) -> Result<(), SendError> {
        let record = self.records.get(&id).ok_or(SendError::UnknownMessage)?;
        if !record.status.is_terminal() {
            return Err(SendError::InvalidTransition);
        }
        self.records.remove(&id);
        Ok(())
    }

    /// Consume at most limit terminal results in stable message ID order.
    /// Pending records and the packet/sequence watermarks remain untouched.
    /// No message body or datagram is returned.
    pub fn take_terminal(&mut self, limit: usize) -> Vec<(MessageId, SendStatus)> {
        let ids: Vec<_> = self
            .records
            .iter()
            .filter(|(_, record)| record.status.is_terminal())
            .take(limit)
            .map(|(id, _)| *id)
            .collect();
        ids.into_iter()
            .filter_map(|id| self.records.remove(&id).map(|record| (id, record.status)))
            .collect()
    }

    /// Invalidate an exact peer, returning only newly terminal records.
    /// The owner must discard outstanding dispatch decisions before proceeding.
    pub fn invalidate_peer(&mut self, peer: &PeerKey) -> Vec<(MessageId, SendStatus)> {
        let mut invalidated = Vec::new();
        for (id, record) in &mut self.records {
            if &record.peer == peer && !record.status.is_terminal() {
                record.status = invalidated_status(record.status);
                invalidated.push((*id, record.status));
            }
        }
        invalidated
    }

    /// Close and drain all results, preserving terminal states and the packet watermark.
    /// The owner must discard outstanding dispatch decisions.
    pub fn close(&mut self) -> Vec<(MessageId, SendStatus)> {
        self.closed = true;
        std::mem::take(&mut self.records)
            .into_iter()
            .map(|(id, record)| (id, invalidated_status(record.status)))
            .collect()
    }

    /// Explicit recovery only after closing, with a strictly newer epoch.
    /// The owner must preserve the shared wire-number watermark across process
    /// restarts too; this in-memory state cannot establish that by itself.
    pub fn restart(&mut self, session: u64) -> Result<(), SendError> {
        if !self.closed || session <= self.session {
            return Err(SendError::InvalidSession);
        }
        self.session = session;
        self.next_sequence = Some(1);
        self.closed = false;
        Ok(())
    }
}

fn invalidated_status(status: SendStatus) -> SendStatus {
    match status {
        SendStatus::Queued => SendStatus::CancelledUnsent,
        SendStatus::Submitting | SendStatus::WaitingForAck => SendStatus::OutcomeUnknown,
        terminal => terminal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    const SESSION: u64 = 11;

    fn peer() -> PeerKey {
        PeerKey {
            interface_scope: 7,
            endpoint: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 2425),
            sender_name: b"remote".to_vec(),
            sender_host: b"host".to_vec(),
        }
    }

    fn draft(peer: &PeerKey, packet: u32, request_ack: bool) -> TextDraft<'_> {
        TextDraft {
            peer,
            packet_number: packet,
            sender_name: "local",
            sender_host: "host",
            encoding: TextEncoding::Utf8,
            body: "fixture:你好\n",
            request_ack,
        }
    }

    fn ack(state: &mut SendState, peer: &PeerKey, number: u32) -> AckOutcome {
        let wire = format!("1:999:remote:host:33:{number}\0");
        state.receive_ack(
            SESSION,
            peer.interface_scope,
            peer.endpoint,
            Some(peer),
            wire.as_bytes(),
        )
    }

    fn waiting(state: &mut SendState, peer: &PeerKey, number: u32) -> MessageId {
        let id = state.enqueue(draft(peer, number, true)).unwrap();
        assert_eq!(
            state.record_local_result(id, LocalSendResult::Submitted),
            Ok(SendStatus::WaitingForAck)
        );
        id
    }

    #[test]
    fn distinct_application_id_and_immutable_wire() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let id = state.enqueue(draft(&peer, 800, true)).unwrap();
        assert_eq!(
            id,
            MessageId {
                session: SESSION,
                sequence: 1,
            }
        );
        let record = state.record(id).unwrap();
        assert_eq!(record.peer(), &peer);
        assert_eq!(record.packet_number(), 800);
        assert_eq!(record.status(), SendStatus::Queued);
        let bytes = record.datagram().to_vec();
        assert_eq!(
            TextEnvelope::parse(&bytes).unwrap().payload,
            TextPayload::Message {
                body: "fixture:你好\n",
                request_ack: true,
            }
        );
        state
            .record_local_result(id, LocalSendResult::Submitted)
            .unwrap();
        assert_eq!(ack(&mut state, &peer, 800), AckOutcome::Matched(id));
        assert_eq!(state.record(id).unwrap().datagram(), bytes);
    }

    #[test]
    fn ack_extension_not_header_number_and_duplicate_ack() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let id = waiting(&mut state, &peer, 800);
        assert_eq!(
            state.receive_ack(
                SESSION,
                peer.interface_scope,
                peer.endpoint,
                Some(&peer),
                b"1:800:remote:host:33:999\0",
            ),
            AckOutcome::Unmatched
        );
        assert_eq!(ack(&mut state, &peer, 800), AckOutcome::Matched(id));
        assert_eq!(ack(&mut state, &peer, 800), AckOutcome::AlreadyMatched(id));
        assert_eq!(state.record(id).unwrap().status(), SendStatus::AckMatched);
    }

    #[test]
    fn ack_before_local_submit_is_not_success() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let id = state.enqueue(draft(&peer, 10, true)).unwrap();
        assert_eq!(ack(&mut state, &peer, 10), AckOutcome::NotWaiting);
        assert_eq!(state.record(id).unwrap().status(), SendStatus::Queued);
        state
            .record_local_result(id, LocalSendResult::Submitted)
            .unwrap();
        assert_eq!(ack(&mut state, &peer, 10), AckOutcome::Matched(id));
    }

    #[test]
    fn local_failure_and_no_ack_are_not_remote_confirmation() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let failed = state.enqueue(draft(&peer, 10, true)).unwrap();
        let no_ack = state.enqueue(draft(&peer, 11, false)).unwrap();
        assert_eq!(
            state.record_local_result(failed, LocalSendResult::NotSubmitted),
            Ok(SendStatus::LocalFailure)
        );
        assert_eq!(
            state.record_local_result(no_ack, LocalSendResult::Submitted),
            Ok(SendStatus::SentWithoutAck)
        );
        assert_eq!(ack(&mut state, &peer, 10), AckOutcome::NotWaiting);
        assert_eq!(ack(&mut state, &peer, 11), AckOutcome::NotWaiting);
        for id in [failed, no_ack] {
            assert_eq!(
                state.record_local_result(id, LocalSendResult::Submitted),
                Err(SendError::InvalidTransition)
            );
        }
    }

    #[test]
    fn independent_messages_ack_out_of_order() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let first = waiting(&mut state, &peer, 10);
        let second = waiting(&mut state, &peer, 20);
        assert_eq!(second.sequence, first.sequence + 1);
        assert_eq!(ack(&mut state, &peer, 20), AckOutcome::Matched(second));
        assert_eq!(
            state.record(first).unwrap().status(),
            SendStatus::WaitingForAck
        );
        assert_eq!(ack(&mut state, &peer, 10), AckOutcome::Matched(first));
    }

    #[test]
    fn wrong_authorized_peer_scope_endpoint_and_identity_do_not_match() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let id = waiting(&mut state, &peer, 10);
        let mut other = peer.clone();
        other.interface_scope += 1;
        assert_eq!(ack(&mut state, &other, 10), AckOutcome::Unmatched);
        other = peer.clone();
        other.endpoint.set_port(2426);
        assert_eq!(ack(&mut state, &other, 10), AckOutcome::Unmatched);
        other = peer.clone();
        other.sender_name = b"other".to_vec();
        assert_eq!(ack(&mut state, &other, 10), AckOutcome::Unauthorized);
        other = peer.clone();
        other.sender_host = b"other".to_vec();
        assert_eq!(
            state.receive_ack(
                SESSION,
                other.interface_scope,
                other.endpoint,
                Some(&other),
                b"1:999:remote:other:33:10\0",
            ),
            AckOutcome::Unmatched
        );
        assert_eq!(
            state.record(id).unwrap().status(),
            SendStatus::WaitingForAck
        );
    }

    #[test]
    fn ingress_metadata_and_missing_authorization_rejected() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let id = waiting(&mut state, &peer, 10);
        let wire = b"1:999:remote:host:33:10\0";
        let wrong = SocketAddrV4::new(*peer.endpoint.ip(), 2426);
        for (scope, endpoint, authorized) in [
            (peer.interface_scope, peer.endpoint, None),
            (0, peer.endpoint, Some(&peer)),
            (peer.interface_scope + 1, peer.endpoint, Some(&peer)),
            (peer.interface_scope, wrong, Some(&peer)),
        ] {
            assert_eq!(
                state.receive_ack(SESSION, scope, endpoint, authorized, wire),
                AckOutcome::Unauthorized
            );
        }
        assert_eq!(
            state.record(id).unwrap().status(),
            SendStatus::WaitingForAck
        );
    }

    #[test]
    fn malformed_and_non_ack_cannot_change_state() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let id = waiting(&mut state, &peer, 10);
        let mut receive = |wire: &[u8]| {
            state.receive_ack(
                SESSION,
                peer.interface_scope,
                peer.endpoint,
                Some(&peer),
                wire,
            )
        };
        assert!(matches!(
            receive(b"1:999:remote:host:33:10"),
            AckOutcome::Malformed(_)
        ));
        assert_eq!(receive(b"1:999:remote:host:32:hello\0"), AckOutcome::NotAck);
        assert_eq!(
            state.record(id).unwrap().status(),
            SendStatus::WaitingForAck
        );
    }

    #[test]
    fn packet_watermark_survives_release_and_refuses_wrap() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let id = waiting(&mut state, &peer, u32::MAX);
        assert_eq!(ack(&mut state, &peer, u32::MAX), AckOutcome::Matched(id));
        state.remove_terminal(id).unwrap();
        assert!(state.is_empty());
        for number in [0, u32::MAX] {
            assert_eq!(
                state.enqueue(draft(&peer, number, true)),
                Err(SendError::PacketNumberNotIncreasing)
            );
        }
        assert_eq!(ack(&mut state, &peer, u32::MAX), AckOutcome::Unmatched);
    }

    #[test]
    fn invalid_draft_does_not_consume_number_or_id() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let invalid = TextDraft {
            body: "",
            ..draft(&peer, 10, true)
        };
        assert!(matches!(
            state.enqueue(invalid),
            Err(SendError::InvalidEnvelope(_))
        ));
        let mut other = peer.clone();
        other.sender_name.clear();
        assert_eq!(
            state.enqueue(draft(&other, 10, true)),
            Err(SendError::InvalidPeer)
        );
        let id = state.enqueue(draft(&peer, 10, true)).unwrap();
        assert_eq!(id.sequence, 1);
        assert_eq!(state.len(), 1);
    }

    #[test]
    fn bounded_records_do_not_evict_pending_and_can_release_terminal() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let first = state.enqueue(draft(&peer, 0, true)).unwrap();
        for packet in 1..MAX_SEND_RECORDS as u32 {
            let mut destination = peer.clone();
            destination.interface_scope += packet / MAX_SEND_RECORDS_PER_PEER as u32;
            state.enqueue(draft(&destination, packet, true)).unwrap();
        }
        let next = MAX_SEND_RECORDS as u32;
        assert_eq!(
            state.enqueue(draft(&peer, next, true)),
            Err(SendError::CapacityReached)
        );
        assert_eq!(
            state.remove_terminal(first),
            Err(SendError::InvalidTransition)
        );
        state
            .record_local_result(first, LocalSendResult::NotSubmitted)
            .unwrap();
        state.remove_terminal(first).unwrap();
        let id = state.enqueue(draft(&peer, next, true)).unwrap();
        assert_eq!(id.sequence, MAX_SEND_RECORDS as u64 + 1);
        assert_eq!(state.len(), MAX_SEND_RECORDS);
    }

    #[test]
    fn take_terminal_is_bounded_ordered_and_never_removes_pending() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let waiting_id = waiting(&mut state, &peer, 10);
        let first = state.enqueue(draft(&peer, 11, false)).unwrap();
        state
            .record_local_result(first, LocalSendResult::Submitted)
            .unwrap();
        let second = state.enqueue(draft(&peer, 12, true)).unwrap();
        state
            .record_local_result(second, LocalSendResult::NotSubmitted)
            .unwrap();

        assert!(state.take_terminal(0).is_empty());
        assert_eq!(state.len(), 3);
        assert_eq!(
            state.take_terminal(1),
            vec![(first, SendStatus::SentWithoutAck)]
        );
        assert_eq!(
            state.take_terminal(10),
            vec![(second, SendStatus::LocalFailure)]
        );
        assert!(state.take_terminal(10).is_empty());
        assert_eq!(
            state.record(waiting_id).unwrap().status(),
            SendStatus::WaitingForAck
        );
        assert_eq!(
            state.enqueue(draft(&peer, 12, true)),
            Err(SendError::PacketNumberNotIncreasing)
        );
        let next = state.enqueue(draft(&peer, 13, true)).unwrap();
        assert_eq!(next.sequence, second.sequence + 1);
        assert_eq!(ack(&mut state, &peer, 10), AckOutcome::Matched(waiting_id));
        assert_eq!(
            state.take_terminal(1),
            vec![(waiting_id, SendStatus::AckMatched)]
        );
        assert!(state.record(next).is_some());
    }

    #[test]
    fn closed_and_old_sessions_cannot_mutate_new_state() {
        assert!(matches!(SendState::new(0), Err(SendError::InvalidSession)));
        let peer = peer();
        let mut old = SendState::new(SESSION - 1).unwrap();
        let old_id = waiting(&mut old, &peer, 9);
        let _ = old.close();
        assert!(old.is_empty());
        assert_eq!(old.enqueue(draft(&peer, 10, true)), Err(SendError::Closed));
        assert_eq!(ack(&mut old, &peer, 9), AckOutcome::StaleSession);
        let mut state = SendState::new(SESSION).unwrap();
        let id = waiting(&mut state, &peer, 10);
        assert_ne!(old_id, id);
        assert_eq!(
            state.record_local_result(old_id, LocalSendResult::Submitted),
            Err(SendError::UnknownMessage)
        );
        assert_eq!(
            state.receive_ack(
                SESSION - 1,
                peer.interface_scope,
                peer.endpoint,
                Some(&peer),
                b"1:999:remote:host:33:10\0",
            ),
            AckOutcome::StaleSession
        );
        assert_eq!(ack(&mut state, &peer, 9), AckOutcome::Unmatched);
        assert_eq!(ack(&mut state, &peer, 10), AckOutcome::Matched(id));
    }

    #[test]
    fn receive_state_ack_decision_round_trips_through_codec() {
        use crate::text_receive::{ReceiveDisposition, ReceivePolicy, ReceiveState};
        use std::time::Duration;

        let mut state = SendState::new(SESSION).unwrap();
        let remote = peer();
        let id = waiting(&mut state, &remote, 0);
        let local = PeerKey {
            interface_scope: 8,
            endpoint: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 2), 2425),
            sender_name: b"local".to_vec(),
            sender_host: b"host".to_vec(),
        };
        let mut receiver = ReceiveState::new(ReceivePolicy::default()).unwrap();
        let decision = receiver
            .receive(
                Duration::ZERO,
                local.interface_scope,
                local.endpoint,
                Some(&local),
                state.record(id).unwrap().datagram(),
            )
            .unwrap();
        assert_eq!(decision.disposition, ReceiveDisposition::Accepted);
        let ack = decision.ack.unwrap();
        assert_eq!(ack.destination, local.endpoint);
        let bytes = TextEnvelope {
            packet_number: 77,
            sender_name: "remote",
            sender_host: "host",
            encoding: TextEncoding::Ascii,
            payload: TextPayload::Ack {
                original_packet_number: ack.original_packet_number,
            },
        }
        .encode()
        .unwrap();
        assert_eq!(
            state.receive_ack(
                SESSION,
                remote.interface_scope,
                remote.endpoint,
                Some(&remote),
                &bytes,
            ),
            AckOutcome::Matched(id)
        );
    }

    #[test]
    fn local_sequence_exhaustion_never_wraps() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        state.next_sequence = Some(u64::MAX);
        let id = state.enqueue(draft(&peer, 1, true)).unwrap();
        assert_eq!(id.sequence, u64::MAX);
        assert_eq!(
            state.enqueue(draft(&peer, 2, true)),
            Err(SendError::SequenceExhausted)
        );
        assert_eq!(state.len(), 1);
    }

    #[test]
    fn retry_spacing_attempt_limit_and_immutable_bytes() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let id = waiting(&mut state, &peer, 1);
        let bytes = state.record(id).unwrap().datagram().to_vec();
        assert_eq!(
            state.begin_attempt(id, Some(&peer)),
            Err(SendError::TooEarly)
        );
        for (seconds, number) in [(2, 2), (4, 3)] {
            assert!(
                state
                    .advance(Duration::from_secs(seconds))
                    .unwrap()
                    .is_empty()
            );
            let token = state.begin_attempt(id, Some(&peer)).unwrap();
            assert_eq!(token.id(), id);
            assert_eq!(token.number(), number);
            assert_eq!(state.record(id).unwrap().datagram(), bytes);
            assert_eq!(
                state.record_attempt_result(token, LocalSendResult::Submitted),
                Ok(SendStatus::WaitingForAck)
            );
        }
        assert_eq!(
            state.begin_attempt(id, Some(&peer)),
            Err(SendError::AttemptsExhausted)
        );
        assert!(state.advance(Duration::from_secs(5)).unwrap().is_empty());
        assert_eq!(
            state.advance(Duration::from_secs(6)).unwrap(),
            vec![(id, SendStatus::OutcomeUnknown)]
        );
        assert_eq!(ack(&mut state, &peer, 1), AckOutcome::NotWaiting);
        assert!(state.advance(Duration::from_secs(7)).unwrap().is_empty());
        state.remove_terminal(id).unwrap();
    }

    #[test]
    fn deadline_distinguishes_unsent_and_inflight() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let queued = state.enqueue(draft(&peer, 1, true)).unwrap();
        let submitting = state.enqueue(draft(&peer, 2, true)).unwrap();
        let token = state.begin_attempt(submitting, Some(&peer)).unwrap();
        let sent = waiting(&mut state, &peer, 3);
        assert!(
            state
                .advance(SEND_DEADLINE - Duration::from_millis(1))
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            state.advance(SEND_DEADLINE).unwrap(),
            vec![
                (queued, SendStatus::ExpiredUnsent),
                (submitting, SendStatus::OutcomeUnknown),
                (sent, SendStatus::OutcomeUnknown),
            ]
        );
        assert_eq!(ack(&mut state, &peer, 3), AckOutcome::NotWaiting);
        assert_eq!(
            state.record_attempt_result(token, LocalSendResult::Submitted),
            Err(SendError::InvalidAttempt)
        );
    }

    #[test]
    fn stale_attempt_cannot_override_retry_or_ack() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let id = state.enqueue(draft(&peer, 1, true)).unwrap();
        let first = state.begin_attempt(id, Some(&peer)).unwrap();
        assert_eq!(ack(&mut state, &peer, 1), AckOutcome::NotWaiting);
        assert_eq!(
            state.begin_attempt(id, Some(&peer)),
            Err(SendError::InvalidTransition)
        );
        state
            .record_attempt_result(first, LocalSendResult::Submitted)
            .unwrap();
        state.advance(RETRY_INTERVAL).unwrap();
        let retry = state.begin_attempt(id, Some(&peer)).unwrap();
        assert_eq!(
            state.record_attempt_result(first, LocalSendResult::NotSubmitted),
            Err(SendError::InvalidAttempt)
        );
        assert_eq!(ack(&mut state, &peer, 1), AckOutcome::Matched(id));
        assert_eq!(
            state.record_attempt_result(retry, LocalSendResult::Indeterminate),
            Err(SendError::InvalidAttempt)
        );
        assert_eq!(state.record(id).unwrap().status(), SendStatus::AckMatched);
    }

    #[test]
    fn failed_retry_does_not_erase_prior_submission() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let id = waiting(&mut state, &peer, 1);
        state.advance(RETRY_INTERVAL).unwrap();
        let retry = state.begin_attempt(id, Some(&peer)).unwrap();
        assert_eq!(
            state.record_attempt_result(retry, LocalSendResult::NotSubmitted),
            Ok(SendStatus::WaitingForAck)
        );
        assert_eq!(ack(&mut state, &peer, 1), AckOutcome::Matched(id));
    }

    #[test]
    fn uncertain_submission_is_not_retried_or_claimed_successful() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        for (number, request_ack) in [(1, true), (2, false)] {
            let id = state.enqueue(draft(&peer, number, request_ack)).unwrap();
            let token = state.begin_attempt(id, Some(&peer)).unwrap();
            assert_eq!(
                state.record_attempt_result(token, LocalSendResult::Indeterminate),
                Ok(SendStatus::OutcomeUnknown)
            );
            assert_eq!(
                state.begin_attempt(id, Some(&peer)),
                Err(SendError::InvalidTransition)
            );
            assert_eq!(ack(&mut state, &peer, number), AckOutcome::NotWaiting);
        }
    }

    #[test]
    fn clock_regression_and_large_jump_never_create_catchup_attempts() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let id = waiting(&mut state, &peer, 1);
        state.advance(Duration::from_secs(9)).unwrap();
        assert_eq!(
            state.advance(Duration::from_secs(8)),
            Err(SendError::ClockRegressed)
        );
        let token = state.begin_attempt(id, Some(&peer)).unwrap();
        assert_eq!(token.number(), 2);
        assert_eq!(state.record(id).unwrap().attempts(), 2);
        state
            .record_attempt_result(token, LocalSendResult::Submitted)
            .unwrap();
        assert_eq!(
            state.advance(Duration::from_secs(100)).unwrap(),
            vec![(id, SendStatus::OutcomeUnknown)]
        );
    }

    #[test]
    fn peer_capacity_counts_terminal_and_releases_only_explicitly() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let first = state.enqueue(draft(&peer, 0, false)).unwrap();
        state
            .record_local_result(first, LocalSendResult::Submitted)
            .unwrap();
        for packet in 1..MAX_SEND_RECORDS_PER_PEER as u32 {
            state.enqueue(draft(&peer, packet, true)).unwrap();
        }
        let next = MAX_SEND_RECORDS_PER_PEER as u32;
        assert_eq!(
            state.enqueue(draft(&peer, next, true)),
            Err(SendError::PeerCapacityReached)
        );
        let mut other = peer.clone();
        other.interface_scope += 1;
        state.enqueue(draft(&other, next, true)).unwrap();
        state.remove_terminal(first).unwrap();
        assert!(state.enqueue(draft(&peer, next + 1, true)).is_ok());
    }

    #[test]
    fn authorization_is_rechecked_and_invalidation_is_peer_specific() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let mut other = peer.clone();
        other.interface_scope += 1;
        let queued = state.enqueue(draft(&peer, 1, true)).unwrap();
        let sent = waiting(&mut state, &peer, 2);
        let unaffected = waiting(&mut state, &other, 3);
        assert_eq!(
            state.begin_attempt(queued, None),
            Err(SendError::Unauthorized)
        );
        assert_eq!(
            state.begin_attempt(queued, Some(&other)),
            Err(SendError::Unauthorized)
        );
        state.advance(RETRY_INTERVAL).unwrap();

        assert_eq!(
            state.invalidate_peer(&peer),
            vec![
                (queued, SendStatus::CancelledUnsent),
                (sent, SendStatus::OutcomeUnknown)
            ]
        );
        assert!(state.invalidate_peer(&peer).is_empty());
        assert_eq!(ack(&mut state, &peer, 2), AckOutcome::NotWaiting);
        assert_eq!(ack(&mut state, &other, 3), AckOutcome::Matched(unaffected));
    }

    #[test]
    fn close_and_restart_preserve_watermark_and_reject_old_tokens() {
        let mut state = SendState::new(SESSION).unwrap();
        let peer = peer();
        let queued = state.enqueue(draft(&peer, 1, true)).unwrap();
        let submitting = state.enqueue(draft(&peer, 2, true)).unwrap();
        let token = state.begin_attempt(submitting, Some(&peer)).unwrap();
        let terminal = waiting(&mut state, &peer, 3);
        assert_eq!(ack(&mut state, &peer, 3), AckOutcome::Matched(terminal));
        assert_eq!(state.restart(SESSION + 1), Err(SendError::InvalidSession));
        assert_eq!(
            state.close(),
            vec![
                (queued, SendStatus::CancelledUnsent),
                (submitting, SendStatus::OutcomeUnknown),
                (terminal, SendStatus::AckMatched),
            ]
        );
        assert!(state.close().is_empty());
        assert_eq!(state.restart(SESSION), Err(SendError::InvalidSession));
        state.restart(SESSION + 1).unwrap();
        assert_eq!(
            state.enqueue(draft(&peer, 3, true)),
            Err(SendError::PacketNumberNotIncreasing)
        );
        let id = state.enqueue(draft(&peer, 4, true)).unwrap();
        assert_eq!(id.session, SESSION + 1);
        assert_eq!(id.sequence, 1);
        assert_eq!(
            state.record_attempt_result(token, LocalSendResult::Submitted),
            Err(SendError::UnknownMessage)
        );
        assert_eq!(ack(&mut state, &peer, 4), AckOutcome::StaleSession);
        assert_eq!(
            state.receive_ack(
                SESSION + 1,
                peer.interface_scope,
                peer.endpoint,
                Some(&peer),
                b"1:999:remote:host:33:2\0",
            ),
            AckOutcome::Unmatched
        );
    }
}
