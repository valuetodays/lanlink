//! P03.03B1: pure wire-number allocation, independent of sockets and storage.
//! The owner must establish durable, disjoint ranges and epochs before enabling
//! text transport. Constructing or using this module alone proves neither.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PacketNumberError {
    InvalidEpoch,
    InvalidRange,
    RangeNotExhausted,
    RangeNotIncreasing,
    Exhausted,
    Closed,
    NotClosed,
}

/// Existing discovery-only policy: a u64 seed and no wrap. In particular,
/// u64::MAX is never emitted, preserving the original discovery contract.
/// Do not use this allocator alongside the shared allocator in text mode.
pub struct DiscoveryNumbers {
    next: u64,
}

impl DiscoveryNumbers {
    pub fn new(seed: u64) -> Result<Self, PacketNumberError> {
        if seed == u64::MAX {
            return Err(PacketNumberError::Exhausted);
        }
        Ok(Self { next: seed })
    }

    pub fn allocate(&mut self) -> Result<u64, PacketNumberError> {
        let number = self.next;
        self.next = number.checked_add(1).ok_or(PacketNumberError::Exhausted)?;
        Ok(number)
    }
}

/// One non-cloneable allocator for all new discovery, SENDMSG and RECVMSG
/// headers in an explicitly enabled text session. A retry uses previously
/// stored bytes instead of allocating again. Range endpoints are inclusive.
/// The caller must reserve the whole range durably before passing it here.
pub struct SharedPacketNumbers {
    epoch: u64,
    next: Option<u32>,
    reserved_through: u32,
    closed: bool,
}

impl SharedPacketNumbers {
    /// Initial in-memory state, not a persistent initialization procedure.
    pub fn new(epoch: u64, first: u32, last: u32) -> Result<Self, PacketNumberError> {
        if epoch == 0 {
            return Err(PacketNumberError::InvalidEpoch);
        }
        if first > last {
            return Err(PacketNumberError::InvalidRange);
        }
        Ok(Self {
            epoch,
            next: Some(first),
            reserved_through: last,
            closed: false,
        })
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// The entire reserved range (including unused numbers) is spent on recovery.
    pub fn reserved_through(&self) -> u32 {
        self.reserved_through
    }

    /// Consume a fresh number permanently, before encoding/submission.
    /// Failure of a later operation does not permit releasing a number.
    pub fn allocate(&mut self) -> Result<u32, PacketNumberError> {
        if self.closed {
            return Err(PacketNumberError::Closed);
        }
        let number = self.next.ok_or(PacketNumberError::Exhausted)?;
        self.next = if number == self.reserved_through {
            None
        } else {
            number.checked_add(1)
        };
        Ok(number)
    }

    fn validate_new_range(&self, first: u32, last: u32) -> Result<(), PacketNumberError> {
        if first > last {
            return Err(PacketNumberError::InvalidRange);
        }
        if first <= self.reserved_through {
            return Err(PacketNumberError::RangeNotIncreasing);
        }
        Ok(())
    }

    /// Install a fresh disjoint, already-reserved range in the current epoch,
    /// only after consuming the prior range. Not a disk or lock operation.
    pub fn extend(&mut self, first: u32, last: u32) -> Result<(), PacketNumberError> {
        if self.closed {
            return Err(PacketNumberError::Closed);
        }
        if self.next.is_some() {
            return Err(PacketNumberError::RangeNotExhausted);
        }
        self.validate_new_range(first, last)?;
        self.next = Some(first);
        self.reserved_through = last;
        Ok(())
    }

    /// Permanently discard any unused numbers of this reservation.
    pub fn close(&mut self) {
        self.closed = true;
        self.next = None;
    }

    /// Reopen only after closure, with a strictly newer epoch and a range
    /// above the whole previous reservation. The owner must also invalidate
    /// old dispatch decisions and reopen its send/receive state separately.
    pub fn restart(&mut self, epoch: u64, first: u32, last: u32) -> Result<(), PacketNumberError> {
        if !self.closed {
            return Err(PacketNumberError::NotClosed);
        }
        if epoch <= self.epoch {
            return Err(PacketNumberError::InvalidEpoch);
        }
        self.validate_new_range(first, last)?;
        self.epoch = epoch;
        self.next = Some(first);
        self.reserved_through = last;
        self.closed = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipmsg_discovery::DiscoveryEnvelope;
    use crate::ipmsg_text::{TextEncoding, TextEnvelope, TextPayload};
    use crate::peer_table::PeerKey;
    use crate::text_send::{LocalSendResult, SendState, SendStatus, TextDraft};
    use std::net::{Ipv4Addr, SocketAddrV4};
    use std::time::Duration;

    fn peer() -> PeerKey {
        PeerKey {
            interface_scope: 7,
            endpoint: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 2425),
            sender_name: b"remote".to_vec(),
            sender_host: b"host".to_vec(),
        }
    }

    fn draft<'a>(peer: &'a PeerKey, packet_number: u32, body: &'a str) -> TextDraft<'a> {
        TextDraft {
            peer,
            packet_number,
            sender_name: "local",
            sender_host: "host",
            encoding: TextEncoding::Ascii,
            body,
            request_ack: true,
        }
    }

    #[test]
    fn legacy_discovery_keeps_u64_contract() {
        let mut numbers = DiscoveryNumbers::new(u64::MAX - 1).unwrap();
        assert_eq!(numbers.allocate(), Ok(u64::MAX - 1));
        assert_eq!(numbers.allocate(), Err(PacketNumberError::Exhausted));
        assert_eq!(numbers.allocate(), Err(PacketNumberError::Exhausted));
        assert!(matches!(
            DiscoveryNumbers::new(u64::MAX),
            Err(PacketNumberError::Exhausted)
        ));
        let mut zero = DiscoveryNumbers::new(0).unwrap();
        assert_eq!(zero.allocate(), Ok(0));
    }

    #[test]
    fn mixed_headers_and_ack_extension_share_one_sequence() {
        let mut numbers = SharedPacketNumbers::new(9, 100, 103).unwrap();
        let discovery = DiscoveryEnvelope {
            packet_number: u64::from(numbers.allocate().unwrap()),
            sender_name: b"local",
            sender_host: b"host",
            command: 1,
            extension: b"",
        }
        .encode()
        .unwrap();
        let peer = peer();
        let mut send = SendState::new(numbers.epoch()).unwrap();
        let id = send
            .enqueue(draft(&peer, numbers.allocate().unwrap(), "fixture"))
            .unwrap();
        let ack = TextEnvelope {
            packet_number: numbers.allocate().unwrap(),
            sender_name: "local",
            sender_host: "host",
            encoding: TextEncoding::Ascii,
            payload: TextPayload::Ack {
                original_packet_number: 77,
            },
        }
        .encode()
        .unwrap();
        assert_eq!(
            DiscoveryEnvelope::parse(&discovery).unwrap().packet_number,
            100
        );
        assert_eq!(send.record(id).unwrap().packet_number(), 101);
        assert_eq!(id.session, 9);
        assert_eq!(id.sequence, 1);
        let ack = TextEnvelope::parse(&ack).unwrap();
        assert_eq!(ack.packet_number, 102);
        assert_eq!(
            ack.payload,
            TextPayload::Ack {
                original_packet_number: 77,
            }
        );
        assert_eq!(numbers.allocate(), Ok(103));
        assert_eq!(numbers.allocate(), Err(PacketNumberError::Exhausted));
    }

    #[test]
    fn no_reallocation_on_retry_and_failed_encoding_consumes_number() {
        let mut numbers = SharedPacketNumbers::new(1, 1, 4).unwrap();
        let peer = peer();
        let mut send = SendState::new(numbers.epoch()).unwrap();
        let bad = numbers.allocate().unwrap();
        assert!(send.enqueue(draft(&peer, bad, "")).is_err());
        let id = send
            .enqueue(draft(&peer, numbers.allocate().unwrap(), "fixture"))
            .unwrap();
        let bytes = send.record(id).unwrap().datagram().to_vec();
        let first = send.begin_attempt(id, Some(&peer)).unwrap();
        assert_eq!(
            send.record_attempt_result(first, LocalSendResult::Submitted),
            Ok(SendStatus::WaitingForAck)
        );
        assert_eq!(numbers.allocate(), Ok(3));
        send.advance(Duration::from_secs(2)).unwrap();
        let second = send.begin_attempt(id, Some(&peer)).unwrap();
        assert_eq!(second.number(), 2);
        assert_eq!(send.record(id).unwrap().datagram(), bytes);
        assert_eq!(send.record(id).unwrap().packet_number(), 2);
        assert_eq!(numbers.allocate(), Ok(4));
    }

    #[test]
    fn zero_epoch_and_reversed_range_are_invalid() {
        assert!(matches!(
            SharedPacketNumbers::new(0, 1, 2),
            Err(PacketNumberError::InvalidEpoch)
        ));
        assert!(matches!(
            SharedPacketNumbers::new(1, 2, 1),
            Err(PacketNumberError::InvalidRange)
        ));
        let mut numbers = SharedPacketNumbers::new(1, 0, 0).unwrap();
        assert_eq!(numbers.allocate(), Ok(0));
        assert_eq!(numbers.allocate(), Err(PacketNumberError::Exhausted));
    }

    #[test]
    fn last_u32_number_never_wraps() {
        let mut numbers = SharedPacketNumbers::new(1, u32::MAX - 1, u32::MAX).unwrap();
        assert_eq!(numbers.allocate(), Ok(u32::MAX - 1));
        assert_eq!(numbers.allocate(), Ok(u32::MAX));
        assert_eq!(numbers.allocate(), Err(PacketNumberError::Exhausted));
        assert_eq!(
            numbers.extend(0, 10),
            Err(PacketNumberError::RangeNotIncreasing)
        );
        numbers.close();
        assert_eq!(
            numbers.restart(2, 0, 10),
            Err(PacketNumberError::RangeNotIncreasing)
        );
    }

    #[test]
    fn range_extension_requires_exhaustion_and_disjoint_reservation() {
        let mut numbers = SharedPacketNumbers::new(4, 10, 11).unwrap();
        assert_eq!(numbers.reserved_through(), 11);
        assert_eq!(
            numbers.extend(12, 13),
            Err(PacketNumberError::RangeNotExhausted)
        );
        assert_eq!(numbers.allocate(), Ok(10));
        assert_eq!(numbers.allocate(), Ok(11));
        assert_eq!(
            numbers.extend(11, 15),
            Err(PacketNumberError::RangeNotIncreasing)
        );
        assert_eq!(
            numbers.extend(15, 14),
            Err(PacketNumberError::InvalidRange)
        );
        assert_eq!(numbers.reserved_through(), 11);
        assert_eq!(numbers.extend(15, 16), Ok(()));
        assert_eq!(numbers.epoch(), 4);
        assert_eq!(numbers.allocate(), Ok(15));
        assert_eq!(numbers.allocate(), Ok(16));
        assert_eq!(numbers.allocate(), Err(PacketNumberError::Exhausted));
    }

    #[test]
    fn recovery_skips_entire_reserved_range_and_rejects_old_epoch() {
        let mut numbers = SharedPacketNumbers::new(4, 10, 20).unwrap();
        assert_eq!(numbers.allocate(), Ok(10));
        assert_eq!(
            numbers.restart(5, 21, 22),
            Err(PacketNumberError::NotClosed)
        );
        numbers.close();
        numbers.close();
        assert_eq!(numbers.allocate(), Err(PacketNumberError::Closed));
        assert_eq!(numbers.extend(21, 22), Err(PacketNumberError::Closed));
        assert_eq!(
            numbers.restart(4, 21, 22),
            Err(PacketNumberError::InvalidEpoch)
        );
        assert_eq!(
            numbers.restart(3, 21, 22),
            Err(PacketNumberError::InvalidEpoch)
        );
        assert_eq!(
            numbers.restart(5, 11, 22),
            Err(PacketNumberError::RangeNotIncreasing)
        );
        assert_eq!(
            numbers.restart(5, 22, 21),
            Err(PacketNumberError::InvalidRange)
        );
        assert_eq!(numbers.epoch(), 4);
        assert_eq!(numbers.reserved_through(), 20);
        assert_eq!(numbers.allocate(), Err(PacketNumberError::Closed));
        assert_eq!(numbers.restart(5, 21, 22), Ok(()));
        assert_eq!(numbers.epoch(), 5);
        assert_eq!(numbers.allocate(), Ok(21));
        assert_eq!(numbers.allocate(), Ok(22));
    }

    #[test]
    fn highest_epoch_cannot_restart_with_wraparound() {
        let mut numbers = SharedPacketNumbers::new(u64::MAX, 1, 2).unwrap();
        numbers.close();
        assert_eq!(
            numbers.restart(0, 3, 4),
            Err(PacketNumberError::InvalidEpoch)
        );
        assert_eq!(
            numbers.restart(u64::MAX, 3, 4),
            Err(PacketNumberError::InvalidEpoch)
        );
        assert_eq!(numbers.allocate(), Err(PacketNumberError::Closed));
    }
}
