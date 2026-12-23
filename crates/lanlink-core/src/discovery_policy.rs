//! Pure IPv4 discovery authorization and scheduling policy (P02.04A).
//! No socket, OS enumeration, or permission to send outside this model.

use crate::ipmsg_discovery::{DiscoveryEnvelope, DiscoveryMode, EnvelopeError};
use crate::peer_table::{Disposition, Observation, PeerChange, PeerPolicy, PeerTable, TableError};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

pub const DISCOVERY_PORT: u16 = 2425;
pub const MAX_SNAPSHOT_ADDRESSES: usize = 256;
pub const MAX_SELECTED_INTERFACES: usize = 8;
pub const ANNOUNCE_INTERVAL: Duration = Duration::from_secs(30);
pub const REPLY_WINDOW: Duration = Duration::from_secs(1);
pub const MAX_REPLIES_PER_WINDOW: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InterfaceSelection {
    pub index: u32,
    pub address: Ipv4Addr,
    pub prefix: u8,
}

/// Trusted OS adapter snapshot, not data provided by a remote peer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InterfaceAddress {
    pub selection: InterfaceSelection,
    pub up: bool,
    pub broadcast_capable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionError {
    SnapshotTooLarge,
    TooManySelections,
    InvalidSubnet,
    DuplicateInterface,
    AmbiguousAddress,
    InterfaceUnavailable,
}

fn usable_unicast(ip: Ipv4Addr) -> bool {
    let first = ip.octets()[0];
    first != 0 && first != 127 && first < 224
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Subnet {
    network: u32,
    mask: u32,
}

impl Subnet {
    /// Initial conservative product range; /31, /32 and /0..15 are not
    /// authorized broadcast networks in this increment.
    pub fn new(address: Ipv4Addr, prefix: u8) -> Result<Self, SelectionError> {
        if !(16..=30).contains(&prefix) || !usable_unicast(address) {
            return Err(SelectionError::InvalidSubnet);
        }
        let mask = u32::MAX << (32 - prefix);
        let network = u32::from(address) & mask;
        let subnet = Self { network, mask };
        if !subnet.contains_host(address) {
            return Err(SelectionError::InvalidSubnet);
        }
        Ok(subnet)
    }

    pub fn network(self) -> Ipv4Addr {
        Ipv4Addr::from(self.network)
    }

    pub fn broadcast(self) -> Ipv4Addr {
        Ipv4Addr::from(self.network | !self.mask)
    }

    pub fn contains_host(self, address: Ipv4Addr) -> bool {
        let value = u32::from(address);
        usable_unicast(address)
            && value & self.mask == self.network
            && value != self.network
            && value != (self.network | !self.mask)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthorizedInterfaces {
    selected: BTreeMap<u32, (InterfaceSelection, Subnet)>,
    local_addresses: BTreeSet<Ipv4Addr>,
}

impl AuthorizedInterfaces {
    /// No auto-selection. A stale, ambiguous or invalid selection rejects
    /// the entire set. One local address per selected interface.
    pub fn select(
        snapshot: &[InterfaceAddress],
        selections: &[InterfaceSelection],
    ) -> Result<Self, SelectionError> {
        if snapshot.len() > MAX_SNAPSHOT_ADDRESSES {
            return Err(SelectionError::SnapshotTooLarge);
        }
        if selections.len() > MAX_SELECTED_INTERFACES {
            return Err(SelectionError::TooManySelections);
        }
        let mut result = Self::default();
        for row in snapshot {
            result.local_addresses.insert(row.selection.address);
        }
        for selection in selections {
            if selection.index == 0 {
                return Err(SelectionError::InterfaceUnavailable);
            }
            let subnet = Subnet::new(selection.address, selection.prefix)?;
            if result.selected.contains_key(&selection.index) {
                return Err(SelectionError::DuplicateInterface);
            }
            let mut matches = snapshot
                .iter()
                .filter(|row| row.selection.address == selection.address);
            let row = matches.next().ok_or(SelectionError::InterfaceUnavailable)?;
            if matches.next().is_some() {
                return Err(SelectionError::AmbiguousAddress);
            }
            if row.selection != *selection || !row.up || !row.broadcast_capable {
                return Err(SelectionError::InterfaceUnavailable);
            }
            result
                .selected
                .insert(selection.index, (*selection, subnet));
        }
        Ok(result)
    }

    /// The interface index and destination must come from actual OS packet
    /// metadata, not a guessed interface based on the source address.
    pub fn admit(&self, ingress: Ingress) -> Option<InterfaceSelection> {
        let (selection, subnet) = self.selected.get(&ingress.interface_index)?;
        let source = *ingress.source.ip();
        if ingress.destination.port() != DISCOVERY_PORT
            || ingress.source.port() == 0
            || !subnet.contains_host(source)
            || self.local_addresses.contains(&source)
            || (*ingress.destination.ip() != selection.address
                && *ingress.destination.ip() != subnet.broadcast())
        {
            return None;
        }
        Some(*selection)
    }

    fn broadcasts(&self, mode: DiscoveryMode) -> Vec<DiscoveryAction> {
        self.selected
            .values()
            .map(|(selection, subnet)| DiscoveryAction {
                interface: *selection,
                destination: SocketAddrV4::new(subnet.broadcast(), DISCOVERY_PORT),
                mode,
            })
            .collect()
    }
}

/// Must be supplied by the OS adapter after complete datagram reception.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ingress {
    pub interface_index: u32,
    pub source: SocketAddrV4,
    pub destination: SocketAddrV4,
}

/// An immediate scheduling decision, not an encoded or sent packet.
/// Do not retain actions across an authorization refresh.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiscoveryAction {
    pub interface: InterfaceSelection,
    pub destination: SocketAddrV4,
    pub mode: DiscoveryMode,
}

#[derive(Debug, PartialEq, Eq)]
pub enum IngressOutcome {
    Rejected,
    Malformed(EnvelopeError),
    Observed {
        observation: Observation,
        reply: Option<DiscoveryAction>,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub struct Tick {
    pub changes: Vec<PeerChange>,
    pub actions: Vec<DiscoveryAction>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Refresh {
    pub changes: Vec<PeerChange>,
    pub selection_error: Option<SelectionError>,
}

pub struct DiscoveryScheduler {
    interfaces: AuthorizedInterfaces,
    peers: PeerTable,
    now: Duration,
    last_announce: Option<Duration>,
    replies: VecDeque<(Duration, Ipv4Addr)>,
    stopped: bool,
}

impl DiscoveryScheduler {
    pub fn new(interfaces: AuthorizedInterfaces, policy: PeerPolicy) -> Result<Self, TableError> {
        Ok(Self {
            interfaces,
            peers: PeerTable::new(policy)?,
            now: Duration::ZERO,
            last_announce: None,
            replies: VecDeque::new(),
            stopped: false,
        })
    }

    pub fn peers(&self) -> &PeerTable {
        &self.peers
    }

    fn clock(&mut self, now: Duration) -> Result<(), TableError> {
        if now < self.now {
            return Err(TableError::ClockRegressed);
        }
        self.now = now;
        Ok(())
    }

    /// Invalid refresh disables all interfaces. Any change to the authorized
    /// set or known local addresses forgets observations conservatively.
    /// Rate history survives refresh, so reconfiguration cannot burst.
    pub fn refresh(
        &mut self,
        now: Duration,
        snapshot: &[InterfaceAddress],
        selections: &[InterfaceSelection],
    ) -> Result<Refresh, TableError> {
        self.clock(now)?;
        let mut changes = self.peers.advance(now)?;
        let (next, selection_error) = match AuthorizedInterfaces::select(snapshot, selections) {
            Ok(next) => (next, None),
            Err(error) => (AuthorizedInterfaces::default(), Some(error)),
        };
        if next != self.interfaces {
            changes.extend(self.peers.forget_all());
            self.interfaces = next;
        }
        Ok(Refresh {
            changes,
            selection_error,
        })
    }

    /// First active tick announces; subsequent announcements are at least
    /// 30 seconds apart. A late tick does not replay missed intervals.
    pub fn tick(&mut self, now: Duration) -> Result<Tick, TableError> {
        self.clock(now)?;
        let changes = self.peers.advance(now)?;
        let mut actions = Vec::new();
        if !self.stopped
            && self
                .last_announce
                .is_none_or(|last| now - last >= ANNOUNCE_INTERVAL)
        {
            actions = self.interfaces.broadcasts(DiscoveryMode::Entry);
            if !actions.is_empty() {
                self.last_announce = Some(now);
            }
        }
        Ok(Tick { changes, actions })
    }

    fn allow_reply(&mut self, source: Ipv4Addr, now: Duration) -> bool {
        while self
            .replies
            .front()
            .is_some_and(|(when, _)| now - *when >= REPLY_WINDOW)
        {
            self.replies.pop_front();
        }
        if self.replies.len() >= MAX_REPLIES_PER_WINDOW
            || self.replies.iter().any(|(_, ip)| *ip == source)
        {
            return false;
        }
        self.replies.push_back((now, source));
        true
    }

    /// Only an accepted ENTRY may produce one unicast ANSENTRY decision.
    /// Replies are globally and per-source-IP limited; no delayed queue.
    pub fn receive(
        &mut self,
        now: Duration,
        ingress: Ingress,
        bytes: &[u8],
    ) -> Result<IngressOutcome, TableError> {
        self.clock(now)?;
        if self.stopped {
            return Ok(IngressOutcome::Rejected);
        }
        let Some(interface) = self.interfaces.admit(ingress) else {
            return Ok(IngressOutcome::Rejected);
        };
        let mode = match DiscoveryEnvelope::parse(bytes).and_then(|packet| packet.mode()) {
            Ok(mode) => mode,
            Err(error) => return Ok(IngressOutcome::Malformed(error)),
        };
        let observation = self
            .peers
            .observe(now, interface.index, ingress.source, bytes)?;
        let reply = if mode == DiscoveryMode::Entry
            && observation.disposition == Disposition::Accepted
            && self.allow_reply(*ingress.source.ip(), now)
        {
            Some(DiscoveryAction {
                interface,
                destination: ingress.source,
                mode: DiscoveryMode::AnswerEntry,
            })
        } else {
            None
        };
        Ok(IngressOutcome::Observed { observation, reply })
    }

    /// Stop once; no retries or guarantee that EXIT reaches another host.
    pub fn stop(&mut self, now: Duration) -> Result<Tick, TableError> {
        self.clock(now)?;
        let mut changes = self.peers.advance(now)?;
        let actions = if self.stopped {
            Vec::new()
        } else {
            self.stopped = true;
            changes.extend(self.peers.forget_all());
            self.interfaces.broadcasts(DiscoveryMode::Exit)
        };
        Ok(Tick { changes, actions })
    }
}
