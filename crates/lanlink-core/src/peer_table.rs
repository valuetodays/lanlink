//! Bounded, unauthenticated discovery observations, not durable identities.
//! The caller supplies elapsed monotonic time and an authorized interface scope.

use crate::ipmsg_discovery::{DiscoveryEnvelope, DiscoveryMode, EnvelopeError};
use std::collections::BTreeMap;
use std::net::SocketAddrV4;
use std::time::Duration;

pub const MAX_PEERS: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeerPolicy {
    pub capacity: usize,
    pub stale_after: Duration,
    pub forget_after: Duration,
    pub offline_retention: Duration,
}

impl Default for PeerPolicy {
    fn default() -> Self {
        Self {
            capacity: 1024,
            stale_after: Duration::from_secs(60),
            forget_after: Duration::from_secs(300),
            offline_retention: Duration::from_secs(60),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PeerKey {
    pub interface_scope: u32,
    pub endpoint: SocketAddrV4,
    pub sender_name: Vec<u8>,
    pub sender_host: Vec<u8>,
}

/// Online means a recent declaration, not authenticated reachability.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeerState {
    Online,
    Stale,
    Offline,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    pub state: PeerState,
    pub last_packet: u64,
    pub last_observed: Duration,
    pub options: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Discovered,
    Updated,
    Stale,
    Offline,
    Reappeared,
    Forgotten,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerChange {
    pub key: PeerKey,
    pub kind: ChangeKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disposition {
    Accepted,
    DuplicateOrOutOfOrder,
    UnknownExit,
    CapacityReached,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Observation {
    pub disposition: Disposition,
    /// Expirations precede changes from the current packet.
    pub changes: Vec<PeerChange>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum TableError {
    InvalidPolicy,
    InvalidSource,
    ClockRegressed,
    InvalidEnvelope(EnvelopeError),
}

pub(crate) fn valid_source(endpoint: SocketAddrV4) -> bool {
    let ip = endpoint.ip();
    endpoint.port() != 0 && !ip.is_unspecified() && !ip.is_multicast() && !ip.is_broadcast()
}

pub struct PeerTable {
    policy: PeerPolicy,
    now: Duration,
    peers: BTreeMap<PeerKey, Peer>,
}

impl PeerTable {
    pub fn new(policy: PeerPolicy) -> Result<Self, TableError> {
        if policy.capacity == 0
            || policy.capacity > MAX_PEERS
            || policy.stale_after.is_zero()
            || policy.forget_after <= policy.stale_after
            || policy.offline_retention.is_zero()
        {
            return Err(TableError::InvalidPolicy);
        }
        Ok(Self {
            policy,
            now: Duration::ZERO,
            peers: BTreeMap::new(),
        })
    }

    pub fn peers(&self) -> &BTreeMap<PeerKey, Peer> {
        &self.peers
    }

    /// Read-only freshness check for text authorization, even before the
    /// discovery owner has emitted its next expiration tick.
    pub fn is_online_at(&self, key: &PeerKey, now: Duration) -> bool {
        now >= self.now
            && self.peers.get(key).is_some_and(|peer| {
                peer.state == PeerState::Online
                    && now >= peer.last_observed
                    && now - peer.last_observed < self.policy.stale_after
            })
    }

    /// Invalidate observations after an interface authorization change.
    /// Forgetting is not evidence of a remote EXIT or an offline device.
    pub fn forget_all(&mut self) -> Vec<PeerChange> {
        std::mem::take(&mut self.peers)
            .into_keys()
            .map(|key| PeerChange {
                key,
                kind: ChangeKind::Forgotten,
            })
            .collect()
    }

    /// A large clock jump can forget a candidate directly, without an
    /// intermediate stale event. Silence alone never yields Offline.
    pub fn advance(&mut self, now: Duration) -> Result<Vec<PeerChange>, TableError> {
        if now < self.now {
            return Err(TableError::ClockRegressed);
        }
        self.now = now;
        let mut changes = Vec::new();
        self.peers.retain(|key, peer| {
            let age = now - peer.last_observed;
            let retention = match peer.state {
                PeerState::Offline => self.policy.offline_retention,
                _ => self.policy.forget_after,
            };
            if age >= retention {
                changes.push(PeerChange {
                    key: key.clone(),
                    kind: ChangeKind::Forgotten,
                });
                return false;
            }
            if peer.state == PeerState::Online && age >= self.policy.stale_after {
                peer.state = PeerState::Stale;
                changes.push(PeerChange {
                    key: key.clone(),
                    kind: ChangeKind::Stale,
                });
            }
            true
        });
        Ok(changes)
    }

    /// Parse a complete datagram, never a truncated prefix. Invalid input
    /// leaves the table and clock unchanged. Scope is supplied by the caller,
    /// not by a remote packet. Authorization belongs to the transport layer.
    pub fn observe(
        &mut self,
        now: Duration,
        interface_scope: u32,
        endpoint: SocketAddrV4,
        datagram: &[u8],
    ) -> Result<Observation, TableError> {
        if !valid_source(endpoint) {
            return Err(TableError::InvalidSource);
        }
        let envelope = DiscoveryEnvelope::parse(datagram).map_err(TableError::InvalidEnvelope)?;
        let mode = envelope.mode().map_err(TableError::InvalidEnvelope)?;
        let mut changes = self.advance(now)?;
        let key = PeerKey {
            interface_scope,
            endpoint,
            sender_name: envelope.sender_name.to_vec(),
            sender_host: envelope.sender_host.to_vec(),
        };

        let disposition = if let Some(peer) = self.peers.get_mut(&key) {
            // Packet numbers are a conservative ordering heuristic, not
            // authenticated sequence numbers. A lower ENTRY after staleness
            // permits a restart/wrap; no other lower packet resets the epoch.
            let restart = mode == DiscoveryMode::Entry
                && envelope.packet_number < peer.last_packet
                && peer.state == PeerState::Stale;
            if envelope.packet_number <= peer.last_packet && !restart {
                Disposition::DuplicateOrOutOfOrder
            } else {
                let previous = peer.state;
                let options_changed = peer.options != envelope.options();
                peer.last_packet = envelope.packet_number;
                peer.last_observed = now;
                peer.options = envelope.options();
                peer.state = if mode == DiscoveryMode::Exit {
                    PeerState::Offline
                } else {
                    PeerState::Online
                };
                let kind = match (previous, peer.state) {
                    (PeerState::Offline, PeerState::Offline) => None,
                    (_, PeerState::Offline) => Some(ChangeKind::Offline),
                    (PeerState::Stale | PeerState::Offline, PeerState::Online) => {
                        Some(ChangeKind::Reappeared)
                    }
                    _ if options_changed => Some(ChangeKind::Updated),
                    _ => None,
                };
                if let Some(kind) = kind {
                    changes.push(PeerChange { key, kind });
                }
                Disposition::Accepted
            }
        } else if mode == DiscoveryMode::Exit {
            Disposition::UnknownExit
        } else if self.peers.len() >= self.policy.capacity {
            Disposition::CapacityReached
        } else {
            self.peers.insert(
                key.clone(),
                Peer {
                    state: PeerState::Online,
                    last_packet: envelope.packet_number,
                    last_observed: now,
                    options: envelope.options(),
                },
            );
            changes.push(PeerChange {
                key,
                kind: ChangeKind::Discovered,
            });
            Disposition::Accepted
        };
        Ok(Observation {
            disposition,
            changes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    fn table() -> PeerTable {
        PeerTable::new(PeerPolicy {
            capacity: 2,
            stale_after: Duration::from_secs(10),
            forget_after: Duration::from_secs(30),
            offline_retention: Duration::from_secs(5),
        })
        .unwrap()
    }

    fn endpoint(last: u8) -> SocketAddrV4 {
        SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, last), 2425)
    }

    fn observe(table: &mut PeerTable, t: u64, packet: u64, command: u32) -> Observation {
        let wire = format!("1:{packet}:user:host:{command}:opaque");
        table
            .observe(Duration::from_secs(t), 1, endpoint(1), wire.as_bytes())
            .unwrap()
    }

    fn kinds(observation: &Observation) -> Vec<ChangeKind> {
        observation.changes.iter().map(|c| c.kind).collect()
    }

    fn only_peer(table: &PeerTable) -> &Peer {
        assert_eq!(table.peers().len(), 1);
        table.peers().values().next().unwrap()
    }

    #[test]
    fn discovery_refresh_and_option_update() {
        let mut t = table();
        assert_eq!(kinds(&observe(&mut t, 0, 1, 1)), [ChangeKind::Discovered]);
        assert!(observe(&mut t, 5, 2, 3).changes.is_empty());
        assert_eq!(only_peer(&t).last_observed, Duration::from_secs(5));
        assert_eq!(
            kinds(&observe(&mut t, 6, 3, 0x0080_0004)),
            [ChangeKind::Updated]
        );
        assert_eq!(only_peer(&t).options, 0x0080_0000);
        assert_eq!(only_peer(&t).state, PeerState::Online);
    }

    #[test]
    fn duplicate_and_delayed_exit_do_not_refresh_or_remove() {
        let mut t = table();
        observe(&mut t, 0, 10, 1);
        for (packet, command) in [(10, 1), (10, 2), (9, 2), (9, 3)] {
            let result = observe(&mut t, 9, packet, command);
            assert_eq!(result.disposition, Disposition::DuplicateOrOutOfOrder);
            assert!(result.changes.is_empty());
        }
        let changes = t.advance(Duration::from_secs(10)).unwrap();
        assert_eq!(changes[0].kind, ChangeKind::Stale);
        assert_eq!(only_peer(&t).last_observed, Duration::ZERO);
    }

    #[test]
    fn silence_is_stale_then_forgotten_never_offline() {
        let mut t = table();
        observe(&mut t, 0, 1, 1);
        assert!(t.advance(Duration::from_secs(9)).unwrap().is_empty());
        assert_eq!(
            t.advance(Duration::from_secs(10)).unwrap()[0].kind,
            ChangeKind::Stale
        );
        assert_eq!(only_peer(&t).state, PeerState::Stale);
        assert!(t.advance(Duration::from_secs(29)).unwrap().is_empty());
        assert_eq!(
            t.advance(Duration::from_secs(30)).unwrap()[0].kind,
            ChangeKind::Forgotten
        );
        assert!(t.peers().is_empty());
    }

    #[test]
    fn exit_and_reappearance_with_offline_retention() {
        let mut t = table();
        assert_eq!(
            observe(&mut t, 0, 1, 2).disposition,
            Disposition::UnknownExit
        );
        observe(&mut t, 0, 2, 1);
        assert_eq!(kinds(&observe(&mut t, 1, 3, 2)), [ChangeKind::Offline]);
        assert_eq!(only_peer(&t).state, PeerState::Offline);
        assert_eq!(
            observe(&mut t, 2, 2, 1).disposition,
            Disposition::DuplicateOrOutOfOrder
        );
        assert_eq!(kinds(&observe(&mut t, 2, 4, 1)), [ChangeKind::Reappeared]);
        observe(&mut t, 3, 5, 2);
        assert!(t.advance(Duration::from_secs(7)).unwrap().is_empty());
        assert_eq!(
            t.advance(Duration::from_secs(8)).unwrap()[0].kind,
            ChangeKind::Forgotten
        );
    }

    #[test]
    fn lower_entry_after_stale_allows_restart_or_wrap() {
        let mut t = table();
        observe(&mut t, 0, u64::MAX, 1);
        assert_eq!(
            observe(&mut t, 9, 0, 1).disposition,
            Disposition::DuplicateOrOutOfOrder
        );
        let result = observe(&mut t, 10, 0, 3);
        assert_eq!(kinds(&result), [ChangeKind::Stale]);
        assert_eq!(result.disposition, Disposition::DuplicateOrOutOfOrder);
        assert_eq!(kinds(&observe(&mut t, 10, 0, 1)), [ChangeKind::Reappeared]);
        assert_eq!(only_peer(&t).last_packet, 0);
    }

    #[test]
    fn names_endpoints_and_scopes_do_not_merge() {
        let mut t = PeerTable::new(PeerPolicy::default()).unwrap();
        for (scope, addr, wire) in [
            (1, endpoint(1), b"1:1:user:host:1:".as_slice()),
            (2, endpoint(1), b"1:1:user:host:1:"),
            (1, endpoint(2), b"1:1:user:host:1:"),
            (1, endpoint(1), b"1:1:other:host:1:"),
        ] {
            assert_eq!(
                t.observe(Duration::ZERO, scope, addr, wire)
                    .unwrap()
                    .disposition,
                Disposition::Accepted
            );
        }
        t.observe(Duration::ZERO, 1, endpoint(1), b"1:2:user:host:2:")
            .unwrap();
        assert_eq!(t.peers().len(), 4);
        assert_eq!(
            t.peers()
                .values()
                .filter(|p| p.state == PeerState::Offline)
                .count(),
            1
        );
    }

    #[test]
    fn capacity_rejects_new_but_allows_existing_and_reclaims() {
        let mut t = table();
        observe(&mut t, 0, 1, 1);
        let wire = b"1:1:user:host:1:";
        t.observe(Duration::ZERO, 1, endpoint(2), wire).unwrap();
        let full = t
            .observe(Duration::from_secs(1), 1, endpoint(3), wire)
            .unwrap();
        assert_eq!(full.disposition, Disposition::CapacityReached);
        assert_eq!(t.peers().len(), 2);
        observe(&mut t, 1, 2, 1);
        let result = t
            .observe(Duration::from_secs(30), 1, endpoint(3), wire)
            .unwrap();
        assert_eq!(result.disposition, Disposition::Accepted);
        assert_eq!(
            kinds(&result),
            [
                ChangeKind::Stale,
                ChangeKind::Forgotten,
                ChangeKind::Discovered
            ]
        );
        assert_eq!(t.peers().len(), 2);
    }

    #[test]
    fn invalid_input_and_clock_regression_leave_state_unchanged() {
        let mut t = table();
        observe(&mut t, 1, 1, 1);
        assert_eq!(
            t.observe(Duration::from_secs(99), 1, endpoint(1), b"bad"),
            Err(TableError::InvalidEnvelope(EnvelopeError::MissingField))
        );
        assert_eq!(
            t.observe(
                Duration::from_secs(99),
                1,
                SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 2425),
                b"1:2:a:b:1:"
            ),
            Err(TableError::InvalidSource)
        );
        assert_eq!(t.advance(Duration::ZERO), Err(TableError::ClockRegressed));
        assert_eq!(only_peer(&t).state, PeerState::Online);
        assert!(t.advance(Duration::from_secs(2)).unwrap().is_empty());
    }

    #[test]
    fn invalid_policy_and_large_jump() {
        for policy in [
            PeerPolicy {
                capacity: 0,
                ..PeerPolicy::default()
            },
            PeerPolicy {
                capacity: MAX_PEERS + 1,
                ..PeerPolicy::default()
            },
            PeerPolicy {
                stale_after: Duration::ZERO,
                ..PeerPolicy::default()
            },
            PeerPolicy {
                forget_after: Duration::from_secs(60),
                ..PeerPolicy::default()
            },
            PeerPolicy {
                offline_retention: Duration::ZERO,
                ..PeerPolicy::default()
            },
        ] {
            assert!(matches!(
                PeerTable::new(policy),
                Err(TableError::InvalidPolicy)
            ));
        }
        let mut t = table();
        observe(&mut t, 0, 1, 1);
        let changes = t.advance(Duration::MAX).unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].kind, ChangeKind::Forgotten);
        assert!(t.peers().is_empty());
    }
}
