//! P03.02A: bounded receive-side text classification and ACK decisions.
//! Bounded owner inbox admission; no socket, identity authentication or transmission.

use crate::discovery_policy::Ingress;
use crate::ipmsg_text::{TextEncoding, TextEnvelope, TextError, TextPayload};
use crate::peer_table::{PeerKey, valid_source};
use std::collections::{BTreeMap, VecDeque, btree_map::Entry};
use std::net::SocketAddrV4;
use std::time::Duration;

pub const MAX_RECEIVED_MESSAGES: usize = 4096;
pub const INBOX_CAPACITY: usize = 64;
pub const MAX_RETENTION: Duration = Duration::from_secs(300);
pub const ACK_INTERVAL: Duration = Duration::from_secs(1);
pub const MAX_ACK_DECISIONS: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceivePolicy {
    pub capacity: usize,
    pub retention: Duration,
}

impl Default for ReceivePolicy {
    fn default() -> Self {
        Self {
            capacity: 1024,
            retention: Duration::from_secs(120),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiveError {
    InvalidPolicy,
    ClockRegressed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiveDisposition {
    Unauthorized,
    Malformed(TextError),
    Accepted,
    Duplicate,
    Conflict,
    CapacityReached,
    QueueFull,
    IncomingAck,
}

/// Immediate decision only; the caller must recheck authorization and
/// output limits before sending. This is not proof that an ACK was sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AckDecision {
    pub interface_scope: u32,
    pub destination: SocketAddrV4,
    pub original_packet_number: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceiveOutcome {
    pub disposition: ReceiveDisposition,
    pub ack: Option<AckDecision>,
}

impl ReceiveOutcome {
    fn without_ack(disposition: ReceiveDisposition) -> Self {
        Self {
            disposition,
            ack: None,
        }
    }
}

// Store exact bounded semantic content rather than a collision-prone hash.
// Do not derive Debug: these records contain private message bodies.
struct Received {
    body: String,
    encoding: TextEncoding,
    request_ack: bool,
    first_seen: Duration,
    last_ack: Option<Duration>,
    ack_count: u8,
}

pub struct ReceiveState {
    policy: ReceivePolicy,
    now: Duration,
    received: BTreeMap<(PeerKey, u32), Received>,
}

impl ReceiveState {
    pub fn new(policy: ReceivePolicy) -> Result<Self, ReceiveError> {
        if policy.capacity == 0
            || policy.capacity > MAX_RECEIVED_MESSAGES
            || policy.retention.is_zero()
            || policy.retention > MAX_RETENTION
        {
            return Err(ReceiveError::InvalidPolicy);
        }
        Ok(Self {
            policy,
            now: Duration::ZERO,
            received: BTreeMap::new(),
        })
    }

    pub fn len(&self) -> usize {
        self.received.len()
    }

    pub fn is_empty(&self) -> bool {
        self.received.is_empty()
    }

    /// Expire at the exact first-seen retention boundary. Retransmission
    /// never extends retention. No unexpired record is evicted for new data.
    pub fn advance(&mut self, now: Duration) -> Result<usize, ReceiveError> {
        if now < self.now {
            return Err(ReceiveError::ClockRegressed);
        }
        self.now = now;
        let before = self.received.len();
        self.received
            .retain(|_, record| now - record.first_seen < self.policy.retention);
        Ok(before - self.received.len())
    }

    /// Call on authorization/session invalidation; discard previously returned
    /// decisions as well. This is not a permanent replay protection mechanism.
    pub fn forget_all(&mut self) {
        self.received.clear();
    }

    /// Caller supplies the actual ingress scope and endpoint, and an exact
    /// peer independently admitted by its current unicast text policy.
    /// Discovery alone is insufficient. Only complete datagrams are accepted.
    /// Accepted is a Core admission decision, not UI delivery or persistence;
    /// integration must reserve delivery capacity before admitting new data.
    pub fn receive(
        &mut self,
        now: Duration,
        interface_scope: u32,
        endpoint: SocketAddrV4,
        authorized_peer: Option<&PeerKey>,
        datagram: &[u8],
    ) -> Result<ReceiveOutcome, ReceiveError> {
        self.receive_inner(
            now,
            interface_scope,
            endpoint,
            authorized_peer,
            datagram,
            None,
        )
    }

    fn receive_inner(
        &mut self,
        now: Duration,
        interface_scope: u32,
        endpoint: SocketAddrV4,
        authorized_peer: Option<&PeerKey>,
        datagram: &[u8],
        mut inbox: Option<&mut VecDeque<ReceivedText>>,
    ) -> Result<ReceiveOutcome, ReceiveError> {
        if now < self.now {
            return Err(ReceiveError::ClockRegressed);
        }
        let Some(peer) = authorized_peer else {
            return Ok(ReceiveOutcome::without_ack(
                ReceiveDisposition::Unauthorized,
            ));
        };
        if interface_scope == 0
            || !valid_source(endpoint)
            || peer.interface_scope != interface_scope
            || peer.endpoint != endpoint
        {
            return Ok(ReceiveOutcome::without_ack(
                ReceiveDisposition::Unauthorized,
            ));
        }
        let envelope = match TextEnvelope::parse(datagram) {
            Ok(envelope) => envelope,
            Err(error) => {
                return Ok(ReceiveOutcome::without_ack(ReceiveDisposition::Malformed(
                    error,
                )));
            }
        };
        if peer.sender_name != envelope.sender_name.as_bytes()
            || peer.sender_host != envelope.sender_host.as_bytes()
        {
            return Ok(ReceiveOutcome::without_ack(
                ReceiveDisposition::Unauthorized,
            ));
        }
        let TextPayload::Message { body, request_ack } = envelope.payload else {
            return Ok(ReceiveOutcome::without_ack(ReceiveDisposition::IncomingAck));
        };
        self.advance(now)?;
        // Conservative initial owner contract: full inbox rejects all text
        // (including duplicates), but the ACK branch above is independent.
        if inbox
            .as_ref()
            .is_some_and(|queue| queue.len() >= INBOX_CAPACITY)
        {
            return Ok(ReceiveOutcome::without_ack(ReceiveDisposition::QueueFull));
        }
        let key = (peer.clone(), envelope.packet_number);
        let full = self.received.len() >= self.policy.capacity;
        let (disposition, record) = match self.received.entry(key) {
            Entry::Occupied(entry) => {
                let record = entry.into_mut();
                if record.body != body
                    || record.encoding != envelope.encoding
                    || record.request_ack != request_ack
                {
                    return Ok(ReceiveOutcome::without_ack(ReceiveDisposition::Conflict));
                }
                (ReceiveDisposition::Duplicate, record)
            }
            Entry::Vacant(entry) => {
                // A slowly consumed message may outlive the dedup TTL. Never
                // admit a second copy while the original is still queued,
                // and do not reset its expired ACK decision budget.
                if let Some(queued) = inbox.as_ref().and_then(|queue| {
                    queue.iter().find(|item| {
                        item.peer == *peer && item.packet_number == envelope.packet_number
                    })
                }) {
                    let disposition = if queued.body == body
                        && queued.encoding == envelope.encoding
                        && queued.request_ack == request_ack
                    {
                        ReceiveDisposition::Duplicate
                    } else {
                        ReceiveDisposition::Conflict
                    };
                    return Ok(ReceiveOutcome::without_ack(disposition));
                }
                if full {
                    return Ok(ReceiveOutcome::without_ack(
                        ReceiveDisposition::CapacityReached,
                    ));
                }
                let record = entry.insert(Received {
                    body: body.to_owned(),
                    encoding: envelope.encoding,
                    request_ack,
                    first_seen: now,
                    last_ack: None,
                    ack_count: 0,
                });
                if let Some(queue) = inbox.as_mut() {
                    queue.push_back(ReceivedText {
                        peer: peer.clone(),
                        packet_number: envelope.packet_number,
                        body: body.to_owned(),
                        encoding: envelope.encoding,
                        request_ack,
                    });
                }
                (ReceiveDisposition::Accepted, record)
            }
        };
        let ack = if record.request_ack
            && record.ack_count < MAX_ACK_DECISIONS
            && record
                .last_ack
                .is_none_or(|last| now - last >= ACK_INTERVAL)
        {
            record.ack_count += 1;
            record.last_ack = Some(now);
            Some(AckDecision {
                interface_scope,
                destination: endpoint,
                original_packet_number: envelope.packet_number,
            })
        } else {
            None
        };
        Ok(ReceiveOutcome { disposition, ack })
    }
}

/// One accepted message awaiting consumption. Never log or derive Debug for
/// this value; it carries private text and the precise remote identity.
pub struct ReceivedText {
    pub peer: PeerKey,
    pub packet_number: u32,
    pub body: String,
    encoding: TextEncoding,
    request_ack: bool,
}

/// Single-owner bounded FIFO and receive deduplication state. Admission and
/// enqueue happen in one synchronous borrow, before returning an ACK decision.
/// No OS transport, send state or peer grant is implemented here.
pub struct TextInbox {
    state: ReceiveState,
    queue: VecDeque<ReceivedText>,
    closed: bool,
}

impl TextInbox {
    pub fn new(policy: ReceivePolicy) -> Result<Self, ReceiveError> {
        Ok(Self {
            state: ReceiveState::new(policy)?,
            queue: VecDeque::with_capacity(INBOX_CAPACITY),
            closed: false,
        })
    }

    pub fn len(&self) -> usize {
        self.queue.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// The caller must obtain authorized_peer through TextPolicy for this
    /// exact ingress/datagram. This is not an independent network permission.
    /// An ACK is only a decision; the owner must recheck policy, native
    /// preflight and budgets before dispatch. No ACK queue is retained.
    pub fn receive(
        &mut self,
        now: Duration,
        ingress: Ingress,
        authorized_peer: Option<&PeerKey>,
        datagram: &[u8],
    ) -> Result<ReceiveOutcome, ReceiveError> {
        if self.closed {
            return Ok(ReceiveOutcome::without_ack(
                ReceiveDisposition::Unauthorized,
            ));
        }
        self.state.receive_inner(
            now,
            ingress.interface_index,
            ingress.source,
            authorized_peer,
            datagram,
            Some(&mut self.queue),
        )
    }

    /// Advance dedup retention even with no traffic. Already admitted queue
    /// entries are not evicted by time or by subsequent packet arrivals.
    pub fn advance(&mut self, now: Duration) -> Result<usize, ReceiveError> {
        self.state.advance(now)
    }

    /// Consuming the FIFO does not delete the bounded dedup record.
    pub fn pop(&mut self) -> Option<ReceivedText> {
        self.queue.pop_front()
    }

    /// Apply the owner's explicit peer revocation. The owner must also
    /// invalidate outstanding ACK decisions and never reuse the revoked grant.
    pub fn revoke_peer(&mut self, peer: &PeerKey) {
        self.queue.retain(|item| &item.peer != peer);
        self.state.received.retain(|(key, _), _| key != peer);
    }

    /// Irreversible for this inbox. Discard undelivered messages and decisions
    /// (the latter must also be discarded by the owner).
    pub fn close(&mut self) {
        self.closed = true;
        self.queue.clear();
        self.state.forget_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    fn state() -> ReceiveState {
        ReceiveState::new(ReceivePolicy {
            capacity: 2,
            retention: Duration::from_secs(10),
        })
        .unwrap()
    }

    fn peer() -> PeerKey {
        PeerKey {
            interface_scope: 1,
            endpoint: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 2425),
            sender_name: b"user".to_vec(),
            sender_host: b"host".to_vec(),
        }
    }

    fn receive(s: &mut ReceiveState, t: u64, p: &PeerKey, bytes: &[u8]) -> ReceiveOutcome {
        s.receive(
            Duration::from_secs(t),
            p.interface_scope,
            p.endpoint,
            Some(p),
            bytes,
        )
        .unwrap()
    }

    const MESSAGE: &[u8] = b"1:7:user:host:288:hello\0";
    const NO_ACK: &[u8] = b"1:8:user:host:32:hello\0";

    #[test]
    fn first_message_and_ack_route() {
        let mut s = state();
        let p = peer();
        assert_eq!(
            receive(&mut s, 0, &p, MESSAGE),
            ReceiveOutcome {
                disposition: ReceiveDisposition::Accepted,
                ack: Some(AckDecision {
                    interface_scope: 1,
                    destination: p.endpoint,
                    original_packet_number: 7,
                }),
            }
        );
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn no_ack_requested_never_replies() {
        let mut s = state();
        let p = peer();
        for (time, disposition) in [
            (0, ReceiveDisposition::Accepted),
            (2, ReceiveDisposition::Duplicate),
        ] {
            assert_eq!(
                receive(&mut s, time, &p, NO_ACK),
                ReceiveOutcome::without_ack(disposition)
            );
        }
    }

    #[test]
    fn duplicate_ack_decisions_have_interval_and_total_cap() {
        let mut s = state();
        let p = peer();
        assert!(receive(&mut s, 0, &p, MESSAGE).ack.is_some());
        for (t, ack) in [(0, false), (1, true), (1, false), (2, true), (9, false)] {
            let result = receive(&mut s, t, &p, MESSAGE);
            assert_eq!(result.disposition, ReceiveDisposition::Duplicate);
            assert_eq!(result.ack.is_some(), ack);
        }
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn changed_content_or_flags_conflict_without_ack() {
        let mut s = state();
        let p = peer();
        receive(&mut s, 0, &p, MESSAGE);
        for bytes in [
            b"1:7:user:host:288:different\0".as_slice(),
            b"1:7:user:host:32:hello\0",
            b"1:7:user:host:8388896:hello\0",
        ] {
            assert_eq!(
                receive(&mut s, 1, &p, bytes),
                ReceiveOutcome::without_ack(ReceiveDisposition::Conflict)
            );
        }
        assert!(receive(&mut s, 1, &p, MESSAGE).ack.is_some());
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn numeric_spelling_is_not_a_new_message() {
        let mut s = state();
        let p = peer();
        receive(&mut s, 0, &p, MESSAGE);
        assert_eq!(
            receive(&mut s, 1, &p, b"1:0007:user:host:288:hello\0").disposition,
            ReceiveDisposition::Duplicate
        );
    }

    #[test]
    fn scopes_endpoints_and_raw_names_are_independent() {
        let p = peer();
        let variants = [
            PeerKey {
                interface_scope: 2,
                ..p.clone()
            },
            PeerKey {
                endpoint: SocketAddrV4::new(*p.endpoint.ip(), 2426),
                ..p.clone()
            },
            PeerKey {
                sender_name: b"other".to_vec(),
                ..p.clone()
            },
            PeerKey {
                sender_host: b"other".to_vec(),
                ..p.clone()
            },
        ];
        for variant in variants {
            let mut s = state();
            receive(&mut s, 0, &p, MESSAGE);
            let wire = format!(
                "1:7:{}:{}:288:hello\0",
                String::from_utf8_lossy(&variant.sender_name),
                String::from_utf8_lossy(&variant.sender_host)
            );
            assert_eq!(
                receive(&mut s, 1, &variant, wire.as_bytes()).disposition,
                ReceiveDisposition::Accepted
            );
            assert_eq!(s.len(), 2);
        }
    }

    #[test]
    fn out_of_order_and_wrapping_numbers_are_distinct() {
        let mut s = state();
        let p = peer();
        for bytes in [
            b"1:4294967295:user:host:32:x\0".as_slice(),
            b"1:0:user:host:32:y\0",
        ] {
            assert_eq!(
                receive(&mut s, 0, &p, bytes).disposition,
                ReceiveDisposition::Accepted
            );
        }
    }

    #[test]
    fn full_cache_rejects_new_but_still_classifies_existing() {
        let mut s = state();
        let p = peer();
        receive(&mut s, 0, &p, MESSAGE);
        receive(&mut s, 0, &p, NO_ACK);
        assert_eq!(
            receive(&mut s, 1, &p, b"1:9:user:host:288:new\0"),
            ReceiveOutcome::without_ack(ReceiveDisposition::CapacityReached)
        );
        assert_eq!(
            receive(&mut s, 1, &p, MESSAGE).disposition,
            ReceiveDisposition::Duplicate
        );
        assert_eq!(s.len(), 2);
    }

    #[test]
    fn expiry_uses_first_seen_and_releases_capacity() {
        let mut s = state();
        let p = peer();
        receive(&mut s, 0, &p, MESSAGE);
        receive(&mut s, 9, &p, MESSAGE);
        assert_eq!(s.advance(Duration::from_secs(9)), Ok(0));
        assert_eq!(s.advance(Duration::from_secs(10)), Ok(1));
        assert!(s.is_empty());
        assert_eq!(
            receive(&mut s, 10, &p, MESSAGE).disposition,
            ReceiveDisposition::Accepted
        );
    }

    #[test]
    fn unauthorized_sources_and_identity_mismatch_do_not_admit() {
        let mut s = state();
        let p = peer();
        for (scope, endpoint, admitted, bytes) in [
            (1, p.endpoint, None, MESSAGE),
            (2, p.endpoint, Some(&p), MESSAGE),
            (0, p.endpoint, Some(&p), MESSAGE),
            (1, SocketAddrV4::new(*p.endpoint.ip(), 0), Some(&p), MESSAGE),
            (
                1,
                p.endpoint,
                Some(&p),
                b"1:7:other:host:288:hello\0".as_slice(),
            ),
        ] {
            assert_eq!(
                s.receive(Duration::from_secs(3), scope, endpoint, admitted, bytes),
                Ok(ReceiveOutcome::without_ack(
                    ReceiveDisposition::Unauthorized
                ))
            );
        }
        assert!(s.is_empty());
        assert_eq!(
            receive(&mut s, 0, &p, MESSAGE).disposition,
            ReceiveDisposition::Accepted
        );
    }

    #[test]
    fn malformed_and_incoming_ack_never_reply_or_consume_cache() {
        let mut s = state();
        let p = peer();
        let bad = receive(&mut s, 3, &p, b"1:7:user:host:288:missing");
        assert!(matches!(bad.disposition, ReceiveDisposition::Malformed(_)));
        assert_eq!(bad.ack, None);
        assert_eq!(
            receive(&mut s, 3, &p, b"1:99:user:host:33:7\0"),
            ReceiveOutcome::without_ack(ReceiveDisposition::IncomingAck)
        );
        assert!(s.is_empty());
        assert_eq!(
            receive(&mut s, 0, &p, MESSAGE).disposition,
            ReceiveDisposition::Accepted
        );
    }

    #[test]
    fn clock_regression_and_session_invalidation() {
        let mut s = state();
        let p = peer();
        receive(&mut s, 5, &p, MESSAGE);
        assert_eq!(
            s.receive(Duration::ZERO, 1, p.endpoint, Some(&p), NO_ACK),
            Err(ReceiveError::ClockRegressed)
        );
        assert_eq!(s.advance(Duration::ZERO), Err(ReceiveError::ClockRegressed));
        assert_eq!(s.len(), 1);
        s.forget_all();
        assert!(s.is_empty());
        assert_eq!(s.advance(Duration::ZERO), Err(ReceiveError::ClockRegressed));
        assert_eq!(
            receive(&mut s, 5, &p, MESSAGE).disposition,
            ReceiveDisposition::Accepted
        );
    }

    #[test]
    fn invalid_policy_rejected() {
        for policy in [
            ReceivePolicy {
                capacity: 0,
                ..ReceivePolicy::default()
            },
            ReceivePolicy {
                capacity: MAX_RECEIVED_MESSAGES + 1,
                ..ReceivePolicy::default()
            },
            ReceivePolicy {
                retention: Duration::ZERO,
                ..ReceivePolicy::default()
            },
            ReceivePolicy {
                retention: MAX_RETENTION + Duration::from_secs(1),
                ..ReceivePolicy::default()
            },
        ] {
            assert!(matches!(
                ReceiveState::new(policy),
                Err(ReceiveError::InvalidPolicy)
            ));
        }
    }

    fn inbox() -> TextInbox {
        TextInbox::new(ReceivePolicy::default()).unwrap()
    }

    fn ingress(p: &PeerKey) -> Ingress {
        Ingress {
            interface_index: p.interface_scope,
            source: p.endpoint,
            destination: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 2), 2425),
        }
    }

    fn inbox_receive(inbox: &mut TextInbox, t: u64, p: &PeerKey, bytes: &[u8]) -> ReceiveOutcome {
        inbox
            .receive(Duration::from_secs(t), ingress(p), Some(p), bytes)
            .unwrap()
    }

    #[test]
    fn inbox_full_rejects_new_and_duplicate_without_ack_then_accepts_retry() {
        let p = peer();
        let mut inbox = inbox();
        for number in 0..INBOX_CAPACITY {
            let bytes = format!("1:{number}:user:host:288:synthetic\0");
            let outcome = inbox_receive(&mut inbox, 0, &p, bytes.as_bytes());
            assert_eq!(outcome.disposition, ReceiveDisposition::Accepted);
            assert!(outcome.ack.is_some());
        }
        assert_eq!(inbox.len(), INBOX_CAPACITY);
        let next = b"1:100:user:host:288:next\0";
        for bytes in [next.as_slice(), b"1:0:user:host:288:synthetic\0"] {
            assert_eq!(
                inbox_receive(&mut inbox, 1, &p, bytes),
                ReceiveOutcome::without_ack(ReceiveDisposition::QueueFull)
            );
        }
        assert_eq!(inbox.state.len(), INBOX_CAPACITY);
        // Incoming ACK classification remains independent of message queue space.
        assert_eq!(
            inbox_receive(&mut inbox, 1, &p, b"1:101:user:host:33:100\0").disposition,
            ReceiveDisposition::IncomingAck
        );
        assert_eq!(inbox.pop().unwrap().packet_number, 0);
        let admitted = inbox_receive(&mut inbox, 1, &p, next);
        assert_eq!(admitted.disposition, ReceiveDisposition::Accepted);
        assert_eq!(admitted.ack.unwrap().original_packet_number, 100);
        for number in 1..INBOX_CAPACITY {
            assert_eq!(inbox.pop().unwrap().packet_number, number as u32);
        }
        assert_eq!(inbox.pop().unwrap().body, "next");
        assert!(inbox.is_empty());
    }

    #[test]
    fn inbox_fifo_consumption_preserves_duplicate_and_ack_budget() {
        let p = peer();
        let mut inbox = inbox();
        assert!(inbox_receive(&mut inbox, 0, &p, MESSAGE).ack.is_some());
        assert_eq!(inbox_receive(&mut inbox, 0, &p, NO_ACK).ack, None);
        let item = inbox.pop().unwrap();
        assert_eq!(item.peer, p);
        assert_eq!(item.packet_number, 7);
        assert_eq!(item.body, "hello");
        for second in 1..=3 {
            let duplicate = inbox_receive(&mut inbox, second, &p, MESSAGE);
            assert_eq!(duplicate.disposition, ReceiveDisposition::Duplicate);
            assert_eq!(duplicate.ack.is_some(), second < 3);
        }
        assert_eq!(inbox.len(), 1);
        assert_eq!(inbox.pop().unwrap().packet_number, 8);
        assert!(inbox.is_empty());
    }

    #[test]
    fn inbox_dedup_capacity_rejects_even_when_queue_has_space() {
        let p = peer();
        let mut inbox = TextInbox::new(ReceivePolicy {
            capacity: 1,
            retention: Duration::from_secs(10),
        })
        .unwrap();
        assert!(inbox_receive(&mut inbox, 0, &p, MESSAGE).ack.is_some());
        inbox.pop().unwrap();
        assert_eq!(
            inbox_receive(&mut inbox, 1, &p, NO_ACK),
            ReceiveOutcome::without_ack(ReceiveDisposition::CapacityReached)
        );
        assert!(inbox.is_empty());
        assert_eq!(
            inbox_receive(&mut inbox, 10, &p, NO_ACK).disposition,
            ReceiveDisposition::Accepted
        );
        assert_eq!(inbox.len(), 1);
    }

    #[test]
    fn inbox_pending_message_survives_retention_without_duplicate_or_fresh_ack() {
        let p = peer();
        let mut inbox = TextInbox::new(ReceivePolicy {
            capacity: 1,
            retention: Duration::from_secs(10),
        })
        .unwrap();
        assert!(inbox_receive(&mut inbox, 0, &p, MESSAGE).ack.is_some());
        assert_eq!(inbox.advance(Duration::from_secs(10)).unwrap(), 1);
        assert_eq!(
            inbox_receive(&mut inbox, 10, &p, MESSAGE),
            ReceiveOutcome::without_ack(ReceiveDisposition::Duplicate)
        );
        assert_eq!(
            inbox_receive(&mut inbox, 10, &p, b"1:7:user:host:288:changed\0"),
            ReceiveOutcome::without_ack(ReceiveDisposition::Conflict)
        );
        assert_eq!(inbox.state.len(), 0);
        assert_eq!(inbox.len(), 1);
        assert_eq!(inbox.pop().unwrap().body, "hello");
        // Once consumed and past retention, old packet numbers may be accepted
        // again; this is bounded deduplication, not permanent replay protection.
        assert_eq!(
            inbox_receive(&mut inbox, 11, &p, MESSAGE).disposition,
            ReceiveDisposition::Accepted
        );
    }

    #[test]
    fn inbox_revocation_is_exact_and_close_discards_all() {
        let p = peer();
        let mut other = p.clone();
        other.endpoint.set_ip(Ipv4Addr::new(192, 0, 2, 3));
        let mut inbox = inbox();
        inbox_receive(&mut inbox, 0, &p, MESSAGE);
        inbox_receive(&mut inbox, 0, &other, MESSAGE);
        inbox_receive(&mut inbox, 0, &p, NO_ACK);
        inbox.revoke_peer(&p);
        assert_eq!(inbox.state.len(), 1);
        assert_eq!(inbox.len(), 1);
        assert_eq!(inbox.pop().unwrap().peer, other);
        inbox_receive(&mut inbox, 1, &other, NO_ACK);
        inbox.close();
        assert!(inbox.is_empty());
        assert!(inbox.state.is_empty());
        assert_eq!(
            inbox_receive(&mut inbox, 2, &other, MESSAGE),
            ReceiveOutcome::without_ack(ReceiveDisposition::Unauthorized)
        );
        assert!(inbox.pop().is_none());
    }

    #[test]
    fn inbox_rejects_bad_identity_scope_and_malformed_without_state_mutation() {
        let p = peer();
        let mut inbox = inbox();
        let now = Duration::from_secs(1);
        assert_eq!(
            inbox
                .receive(now, ingress(&p), None, MESSAGE)
                .unwrap()
                .disposition,
            ReceiveDisposition::Unauthorized
        );
        let mut wrong = ingress(&p);
        wrong.interface_index += 1;
        assert_eq!(
            inbox
                .receive(now, wrong, Some(&p), MESSAGE)
                .unwrap()
                .disposition,
            ReceiveDisposition::Unauthorized
        );
        assert_eq!(
            inbox_receive(&mut inbox, 1, &p, b"1:7:other:host:288:hello\0").disposition,
            ReceiveDisposition::Unauthorized
        );
        assert!(matches!(
            inbox_receive(&mut inbox, 1, &p, b"broken").disposition,
            ReceiveDisposition::Malformed(_)
        ));
        assert!(inbox.is_empty());
        assert!(inbox.state.is_empty());
        assert!(inbox_receive(&mut inbox, 1, &p, MESSAGE).ack.is_some());
        assert_eq!(
            inbox.receive(Duration::ZERO, ingress(&p), Some(&p), NO_ACK),
            Err(ReceiveError::ClockRegressed)
        );
        assert_eq!(inbox.len(), 1);
    }
}
