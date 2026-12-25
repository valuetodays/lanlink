//! P03.03C1 pure text authorization and unified outbound rate limiting.
//! No sockets, dispatch queue or implicit permission from discovery.
use crate::discovery_policy::{
    AuthorizedInterfaces, DISCOVERY_PORT, Ingress, InterfaceAddress, InterfaceSelection,
};
use crate::ipmsg_discovery::valid_name;
use crate::ipmsg_text::TextEnvelope;
use crate::peer_table::{ChangeKind, PeerChange, PeerKey, PeerTable};
use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddrV4;
use std::time::Duration;

pub const MAX_AUTHORIZED_PEERS: usize = 64;
pub const GLOBAL_RATE: u32 = 16;
pub const PEER_RATE: u32 = 4;
const UNIT: u128 = 1_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolicyError {
    InvalidScope,
    InvalidAllowlist,
    ClockRegressed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admission {
    Allowed,
    Unauthorized,
    RateLimited,
}

// Integer token credits preserve fractional refill across polls, with a
// bounded burst and no floating-point or overflow-dependent behavior.
struct Bucket {
    credits: u128,
    rate: u32,
    last: Duration,
}

impl Bucket {
    fn new(rate: u32, now: Duration) -> Self {
        Self {
            credits: u128::from(rate) * UNIT,
            rate,
            last: now,
        }
    }

    fn refill(&mut self, now: Duration) {
        let gained = (now - self.last)
            .as_nanos()
            .saturating_mul(u128::from(self.rate));
        self.credits = self
            .credits
            .saturating_add(gained)
            .min(u128::from(self.rate) * UNIT);
        self.last = now;
    }
}

/// One explicitly opted-in session; no automatic grant on discovery or
/// reappearance. Reauthorization requires a new explicitly authorized session.
/// The owner must apply every discovery transition and native snapshot refresh
/// before text decisions; OS socket/route authorization is still independent.
pub struct TextPolicy {
    scope: AuthorizedInterfaces,
    selection: InterfaceSelection,
    now: Duration,
    peers: BTreeMap<PeerKey, Bucket>,
    global: Bucket,
    revoked: Vec<PeerKey>,
    closed: bool,
}

fn valid_identity(name: &[u8]) -> bool {
    valid_name(name)
        && std::str::from_utf8(name).is_ok_and(|name| !name.chars().any(char::is_control))
}

fn local_destination(selection: InterfaceSelection) -> SocketAddrV4 {
    SocketAddrV4::new(selection.address, DISCOVERY_PORT)
}

fn peer_in_scope(
    scope: &AuthorizedInterfaces,
    selection: InterfaceSelection,
    peer: &PeerKey,
) -> bool {
    peer.interface_scope == selection.index
        && scope
            .admit(Ingress {
                interface_index: peer.interface_scope,
                source: peer.endpoint,
                destination: local_destination(selection),
            })
            .is_some()
        && valid_identity(&peer.sender_name)
        && valid_identity(&peer.sender_host)
}

impl TextPolicy {
    /// Validate an explicit candidate allowlist against a point-in-time native
    /// snapshot, without creating a grant. Online presence is checked by new.
    pub fn validate_allowlist(
        snapshot: &[InterfaceAddress],
        selection: InterfaceSelection,
        allowlist: &[PeerKey],
    ) -> Result<AuthorizedInterfaces, PolicyError> {
        let scope = AuthorizedInterfaces::select(snapshot, &[selection])
            .map_err(|_| PolicyError::InvalidScope)?;
        if allowlist.is_empty() || allowlist.len() > MAX_AUTHORIZED_PEERS {
            return Err(PolicyError::InvalidAllowlist);
        }
        let mut unique = BTreeSet::new();
        for peer in allowlist {
            if !peer_in_scope(&scope, selection, peer) || !unique.insert(peer) {
                return Err(PolicyError::InvalidAllowlist);
            }
        }
        Ok(scope)
    }

    /// All grants are explicit and must already match current online peers.
    /// Reject the entire request on duplicates or any invalid entry.
    pub fn new(
        now: Duration,
        snapshot: &[InterfaceAddress],
        selection: InterfaceSelection,
        allowlist: &[PeerKey],
        table: &PeerTable,
    ) -> Result<Self, PolicyError> {
        let scope = Self::validate_allowlist(snapshot, selection, allowlist)?;
        let mut peers = BTreeMap::new();
        for peer in allowlist {
            if !table.is_online_at(peer, now) {
                return Err(PolicyError::InvalidAllowlist);
            }
            peers.insert(peer.clone(), Bucket::new(PEER_RATE, now));
        }
        Ok(Self {
            scope,
            selection,
            now,
            peers,
            global: Bucket::new(GLOBAL_RATE, now),
            revoked: Vec::new(),
            closed: false,
        })
    }

    pub fn authorized_count(&self) -> usize {
        self.peers.len()
    }

    fn clock(&mut self, now: Duration) -> Result<(), PolicyError> {
        if now < self.now {
            return Err(PolicyError::ClockRegressed);
        }
        self.now = now;
        Ok(())
    }

    fn prune(&mut self, table: &PeerTable) {
        self.peers.retain(|key, _| {
            if table.is_online_at(key, self.now) {
                true
            } else {
                self.revoked.push(key.clone());
                false
            }
        });
    }

    /// Deliver all discovery changes, even when an offline peer reappears
    /// in the same poll. An interface/local-address change closes the policy.
    /// The caller drains revocations into its send/receive lifecycle.
    pub fn refresh(
        &mut self,
        now: Duration,
        snapshot: &[InterfaceAddress],
        table: &PeerTable,
        changes: &[PeerChange],
    ) -> Result<(), PolicyError> {
        self.clock(now)?;
        let next = AuthorizedInterfaces::select(snapshot, &[self.selection]);
        if next.as_ref() != Ok(&self.scope) {
            self.close();
        }
        for change in changes {
            if matches!(
                change.kind,
                ChangeKind::Stale
                    | ChangeKind::Offline
                    | ChangeKind::Forgotten
                    | ChangeKind::Reappeared
            ) {
                self.revoke(&change.key);
            }
        }
        self.prune(table);
        Ok(())
    }

    pub fn revoke(&mut self, peer: &PeerKey) {
        if let Some((key, _)) = self.peers.remove_entry(peer) {
            self.revoked.push(key);
        }
    }

    pub fn close(&mut self) {
        self.closed = true;
        self.revoked
            .extend(std::mem::take(&mut self.peers).into_keys());
    }

    /// Each original grant can be revoked only once, so this is bounded
    /// by MAX_AUTHORIZED_PEERS even if the caller never drains it.
    pub fn take_revoked(&mut self) -> Vec<PeerKey> {
        std::mem::take(&mut self.revoked)
    }

    /// Strict actual ingress metadata plus exact parsed identity. The caller
    /// still runs ReceiveState/SendState; no ACK or message is created here.
    pub fn admit_ingress(
        &mut self,
        now: Duration,
        table: &PeerTable,
        ingress: Ingress,
        datagram: &[u8],
    ) -> Result<Option<PeerKey>, PolicyError> {
        self.clock(now)?;
        self.prune(table);
        if self.closed
            || ingress.destination != local_destination(self.selection)
            || self.scope.admit(ingress).is_none()
        {
            return Ok(None);
        }
        let Ok(envelope) = TextEnvelope::parse(datagram) else {
            return Ok(None);
        };
        Ok(self
            .peers
            .keys()
            .find(|peer| {
                peer.interface_scope == ingress.interface_index
                    && peer.endpoint == ingress.source
                    && peer.sender_name == envelope.sender_name.as_bytes()
                    && peer.sender_host == envelope.sender_host.as_bytes()
            })
            .cloned())
    }

    /// Read-only grant check after the owner's current snapshot refresh.
    /// Does not spend either token bucket and is not native preflight.
    pub fn has_grant(&self, peer: &PeerKey) -> bool {
        !self.closed && self.peers.contains_key(peer)
    }

    /// Charge exactly one ready outbound attempt (new text, retry or ACK)
    /// against both buckets, only if both have a token. No refund on local
    /// submission failure. Caller must check readiness and native preflight
    /// first, then reserve wire number/attempt only after Allowed.
    pub fn admit_outbound(
        &mut self,
        now: Duration,
        table: &PeerTable,
        peer: &PeerKey,
    ) -> Result<Admission, PolicyError> {
        self.clock(now)?;
        self.prune(table);
        if self.closed {
            return Ok(Admission::Unauthorized);
        }
        let Some(bucket) = self.peers.get_mut(peer) else {
            return Ok(Admission::Unauthorized);
        };
        self.global.refill(now);
        bucket.refill(now);
        if self.global.credits < UNIT || bucket.credits < UNIT {
            return Ok(Admission::RateLimited);
        }
        self.global.credits -= UNIT;
        bucket.credits -= UNIT;
        Ok(Admission::Allowed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peer_table::{PeerPolicy, PeerState};
    use std::net::Ipv4Addr;

    const ZERO: Duration = Duration::ZERO;
    const SELECTION: InterfaceSelection = InterfaceSelection {
        index: 7,
        address: Ipv4Addr::new(192, 0, 2, 1),
        prefix: 24,
    };

    fn snapshot() -> [InterfaceAddress; 1] {
        [InterfaceAddress {
            selection: SELECTION,
            up: true,
            broadcast_capable: true,
        }]
    }

    fn peer(n: u8) -> PeerKey {
        PeerKey {
            interface_scope: SELECTION.index,
            endpoint: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, n), 2425),
            sender_name: b"remote".to_vec(),
            sender_host: b"host".to_vec(),
        }
    }

    fn table(keys: &[PeerKey]) -> PeerTable {
        let mut table = PeerTable::new(PeerPolicy::default()).unwrap();
        for key in keys {
            table
                .observe(
                    ZERO,
                    key.interface_scope,
                    key.endpoint,
                    b"1:1:remote:host:1:x",
                )
                .unwrap();
        }
        table
    }

    fn policy(keys: &[PeerKey], table: &PeerTable) -> TextPolicy {
        TextPolicy::new(ZERO, &snapshot(), SELECTION, keys, table).unwrap()
    }

    #[test]
    fn candidate_validation_does_not_require_or_create_online_grants() {
        let key = peer(2);
        let keys = std::slice::from_ref(&key);
        assert!(TextPolicy::validate_allowlist(&snapshot(), SELECTION, keys).is_ok());
        let empty = table(&[]);
        assert!(TextPolicy::new(ZERO, &snapshot(), SELECTION, keys, &empty).is_err());
        let duplicate = [key.clone(), key];
        assert!(TextPolicy::validate_allowlist(&snapshot(), SELECTION, &duplicate).is_err());
        let mut outside = peer(3);
        outside.endpoint.set_ip(Ipv4Addr::new(198, 51, 100, 2));
        assert!(TextPolicy::validate_allowlist(&snapshot(), SELECTION, &[outside]).is_err());
    }

    fn ingress(key: &PeerKey) -> Ingress {
        Ingress {
            interface_index: key.interface_scope,
            source: key.endpoint,
            destination: local_destination(SELECTION),
        }
    }

    #[test]
    fn explicit_bounded_allowlist_and_exact_online_keys() {
        let keys = [peer(2), peer(3)];
        let table = table(&keys);
        assert!(TextPolicy::new(ZERO, &snapshot(), SELECTION, &[], &table).is_err());
        assert!(
            TextPolicy::new(ZERO, &snapshot(), SELECTION, &[peer(2), peer(2)], &table).is_err()
        );
        assert!(TextPolicy::new(ZERO, &snapshot(), SELECTION, &[peer(4)], &table).is_err());
        let many: Vec<_> = (2..=66).map(peer).collect();
        let many_table = self::table(&many);
        assert!(TextPolicy::new(ZERO, &snapshot(), SELECTION, &many, &many_table).is_err());
        assert_eq!(policy(&many[..64], &many_table).authorized_count(), 64);
    }

    #[test]
    fn ingress_requires_exact_scope_destination_endpoint_and_identity() {
        let key = peer(2);
        let table = table(std::slice::from_ref(&key));
        let mut policy = policy(std::slice::from_ref(&key), &table);
        let valid = b"1:8:remote:host:32:fixture\0";
        let input = ingress(&key);
        assert_eq!(
            policy.admit_ingress(ZERO, &table, input, valid).unwrap(),
            Some(key.clone())
        );
        for bad in [
            Ingress {
                interface_index: 8,
                ..input
            },
            Ingress {
                source: peer(3).endpoint,
                ..input
            },
            Ingress {
                source: SocketAddrV4::new(*key.endpoint.ip(), 0),
                ..input
            },
            Ingress {
                source: SocketAddrV4::new(*key.endpoint.ip(), 2426),
                ..input
            },
            Ingress {
                destination: SocketAddrV4::new(SELECTION.address, 2426),
                ..input
            },
            Ingress {
                destination: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 255), 2425),
                ..input
            },
            Ingress {
                destination: SocketAddrV4::new(Ipv4Addr::new(255, 255, 255, 255), 2425),
                ..input
            },
            Ingress {
                destination: SocketAddrV4::new(Ipv4Addr::new(224, 0, 0, 1), 2425),
                ..input
            },
        ] {
            assert!(
                policy
                    .admit_ingress(ZERO, &table, bad, valid)
                    .unwrap()
                    .is_none()
            );
        }
        for bytes in [
            b"1:8:other:host:32:fixture\0".as_slice(),
            b"1:8:remote:other:33:8\0",
            b"bad",
        ] {
            assert!(
                policy
                    .admit_ingress(ZERO, &table, input, bytes)
                    .unwrap()
                    .is_none()
            );
        }
        assert_eq!(
            policy
                .admit_ingress(ZERO, &table, input, b"1:8:remote:host:33:7\0")
                .unwrap(),
            Some(key)
        );
    }

    #[test]
    fn reject_invalid_subnet_sources_and_self_addresses() {
        let keys = [peer(0), peer(1), peer(255), peer(2)];
        let mut table = table(&keys);
        // PeerTable itself rejects limited broadcast, but allows these
        // subnet-specific values; the text scope must independently reject.
        let external = PeerKey {
            endpoint: SocketAddrV4::new(Ipv4Addr::new(192, 0, 3, 2), 2425),
            ..peer(2)
        };
        table
            .observe(
                ZERO,
                SELECTION.index,
                external.endpoint,
                b"1:1:remote:host:1:x",
            )
            .unwrap();
        for key in [&keys[0], &keys[1], &keys[2], &external] {
            assert!(
                TextPolicy::new(
                    ZERO,
                    &snapshot(),
                    SELECTION,
                    std::slice::from_ref(key),
                    &table
                )
                .is_err()
            );
        }
        let mut second = snapshot().to_vec();
        second.push(InterfaceAddress {
            selection: InterfaceSelection {
                index: 8,
                address: *keys[3].endpoint.ip(),
                prefix: 24,
            },
            ..snapshot()[0]
        });
        assert!(TextPolicy::new(ZERO, &second, SELECTION, &keys[3..], &table).is_err());
    }

    #[test]
    fn peer_bucket_exact_fractional_boundary_and_burst_cap() {
        let key = peer(2);
        let table = table(std::slice::from_ref(&key));
        let mut policy = policy(std::slice::from_ref(&key), &table);
        for _ in 0..PEER_RATE {
            assert_eq!(
                policy.admit_outbound(ZERO, &table, &key),
                Ok(Admission::Allowed)
            );
        }
        assert_eq!(
            policy.admit_outbound(Duration::from_millis(249), &table, &key),
            Ok(Admission::RateLimited)
        );
        assert_eq!(
            policy.admit_outbound(Duration::from_millis(250), &table, &key),
            Ok(Admission::Allowed)
        );
        assert_eq!(
            policy.admit_outbound(Duration::from_millis(250), &table, &key),
            Ok(Admission::RateLimited)
        );
        let late = Duration::from_secs(30);
        for _ in 0..PEER_RATE {
            assert_eq!(
                policy.admit_outbound(late, &table, &key),
                Ok(Admission::Allowed)
            );
        }
        assert_eq!(
            policy.admit_outbound(late, &table, &key),
            Ok(Admission::RateLimited)
        );
    }

    #[test]
    fn global_limit_shared_without_charging_rejected_peer() {
        let keys: Vec<_> = (2..=6).map(peer).collect();
        let table = table(&keys);
        let mut policy = policy(&keys, &table);
        for key in &keys[..4] {
            for _ in 0..PEER_RATE {
                assert_eq!(
                    policy.admit_outbound(ZERO, &table, key),
                    Ok(Admission::Allowed)
                );
            }
            assert_eq!(
                policy.admit_outbound(ZERO, &table, key),
                Ok(Admission::RateLimited)
            );
        }
        assert_eq!(
            policy.admit_outbound(ZERO, &table, &keys[4]),
            Ok(Admission::RateLimited)
        );
        assert_eq!(
            policy.admit_outbound(Duration::from_micros(62_499), &table, &keys[4]),
            Ok(Admission::RateLimited)
        );
        assert_eq!(
            policy.admit_outbound(Duration::from_micros(62_500), &table, &keys[4]),
            Ok(Admission::Allowed)
        );
        assert_eq!(
            policy.admit_outbound(Duration::from_millis(250), &table, &keys[0]),
            Ok(Admission::Allowed)
        );
    }

    #[test]
    fn unknown_sources_do_not_create_state_or_consume_tokens() {
        let key = peer(2);
        let table = table(&[key.clone(), peer(3)]);
        let mut policy = policy(std::slice::from_ref(&key), &table);
        for n in 3..=250 {
            assert_eq!(
                policy.admit_outbound(ZERO, &table, &peer(n)),
                Ok(Admission::Unauthorized)
            );
        }
        assert_eq!(policy.authorized_count(), 1);
        assert!(policy.take_revoked().is_empty());
        for _ in 0..PEER_RATE {
            assert_eq!(
                policy.admit_outbound(ZERO, &table, &key),
                Ok(Admission::Allowed)
            );
        }
    }

    #[test]
    fn stale_boundary_and_reappearance_never_restore_authority() {
        let key = peer(2);
        let mut table = table(std::slice::from_ref(&key));
        let mut policy = policy(std::slice::from_ref(&key), &table);
        let stale = Duration::from_secs(60);
        assert!(table.is_online_at(&key, stale - Duration::from_nanos(1)));
        assert_eq!(table.peers()[&key].state, PeerState::Online);
        assert_eq!(
            policy.admit_outbound(stale, &table, &key),
            Ok(Admission::Unauthorized)
        );
        let change = table
            .observe(stale, SELECTION.index, key.endpoint, b"1:2:remote:host:1:x")
            .unwrap();
        policy
            .refresh(stale, &snapshot(), &table, &change.changes)
            .unwrap();
        assert_eq!(policy.take_revoked(), vec![key.clone()]);
        assert!(table.is_online_at(&key, stale));
        assert_eq!(
            policy.admit_outbound(stale, &table, &key),
            Ok(Admission::Unauthorized)
        );
    }

    #[test]
    fn offline_and_reappeared_in_same_poll_are_revoked() {
        let key = peer(2);
        let mut table = table(std::slice::from_ref(&key));
        let mut policy = policy(std::slice::from_ref(&key), &table);
        let mut changes = table
            .observe(ZERO, SELECTION.index, key.endpoint, b"1:2:remote:host:2:x")
            .unwrap()
            .changes;
        changes.extend(
            table
                .observe(ZERO, SELECTION.index, key.endpoint, b"1:3:remote:host:1:x")
                .unwrap()
                .changes,
        );
        assert!(table.is_online_at(&key, ZERO));
        policy.refresh(ZERO, &snapshot(), &table, &changes).unwrap();
        assert_eq!(policy.take_revoked(), vec![key.clone()]);
        assert_eq!(
            policy.admit_outbound(ZERO, &table, &key),
            Ok(Admission::Unauthorized)
        );
    }

    #[test]
    fn interface_change_explicit_revoke_and_clock_regression() {
        let keys = [peer(2), peer(3)];
        let table = table(&keys);
        let mut policy = policy(&keys, &table);
        policy.revoke(&keys[0]);
        policy.revoke(&keys[0]);
        let now = Duration::from_secs(1);
        assert_eq!(
            policy.admit_outbound(now, &table, &keys[1]),
            Ok(Admission::Allowed)
        );
        assert_eq!(
            policy.admit_outbound(ZERO, &table, &keys[1]),
            Err(PolicyError::ClockRegressed)
        );
        let mut changed = snapshot();
        changed[0].up = false;
        policy.refresh(now, &changed, &table, &[]).unwrap();
        policy.refresh(now, &snapshot(), &table, &[]).unwrap();
        assert_eq!(policy.take_revoked(), keys);
        assert_eq!(
            policy.admit_outbound(now, &table, &keys[1]),
            Ok(Admission::Unauthorized)
        );
    }
}
