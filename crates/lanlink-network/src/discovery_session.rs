//! Explicit single-interface discovery candidate. No background worker,
//! automatic selection, Daemon integration, or LAN activation at startup.

use lanlink_core::discovery_policy::{
    AuthorizedInterfaces, DiscoveryAction, DiscoveryScheduler, Ingress, IngressOutcome,
    InterfaceSelection,
};
use lanlink_core::ipmsg_discovery::{DiscoveryEnvelope, DiscoveryMode};
use lanlink_core::packet_numbers::DiscoveryNumbers;
use lanlink_core::peer_table::{PeerChange, PeerPolicy, PeerTable};
use std::io;
use std::time::Duration;

#[cfg(target_os = "linux")]
use crate::linux_udp::LinuxScopedUdp as NativeUdp;
#[cfg(target_os = "windows")]
use crate::windows_udp::WindowsScopedUdp as NativeUdp;

/// Maximum native receive attempts per poll, including malformed packets.
pub const MAX_RECEIVE_ATTEMPTS: usize = 32;

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

struct Identity {
    name: Vec<u8>,
    host: Vec<u8>,
    numbers: DiscoveryNumbers,
}

impl Identity {
    fn new(name: &[u8], host: &[u8], next_packet: u64) -> io::Result<Self> {
        let envelope = DiscoveryEnvelope {
            packet_number: next_packet,
            sender_name: name,
            sender_host: host,
            command: 1,
            extension: b"",
        };
        envelope
            .encode()
            .map_err(|_| invalid("invalid discovery identity"))?;
        let numbers = DiscoveryNumbers::new(next_packet)
            .map_err(|_| invalid("discovery packet sequence exhausted"))?;
        Ok(Self {
            name: name.to_vec(),
            host: host.to_vec(),
            numbers,
        })
    }

    fn encode(&mut self, mode: DiscoveryMode) -> io::Result<Vec<u8>> {
        let number = self
            .numbers
            .allocate()
            .map_err(|_| invalid("discovery packet sequence exhausted"))?;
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
}

type Packet = (Ingress, Vec<u8>);

trait Transport {
    fn send(&mut self, action: DiscoveryAction, bytes: &[u8]) -> io::Result<()>;
    fn receive(&mut self) -> io::Result<Option<Packet>>;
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

    fn is_revoked(&self) -> bool {
        NativeUdp::is_revoked(self)
    }

    fn revoke(&mut self) {
        NativeUdp::revoke(self);
    }
}

struct Session<T: Transport> {
    transport: T,
    scheduler: Option<DiscoveryScheduler>,
    identity: Identity,
}

impl<T: Transport> Session<T> {
    fn new(transport: T, scope: AuthorizedInterfaces, identity: Identity) -> io::Result<Self> {
        let scheduler = DiscoveryScheduler::new(scope, PeerPolicy::default())
            .map_err(|_| invalid("invalid discovery peer policy"))?;
        Ok(Self {
            transport,
            scheduler: Some(scheduler),
            identity,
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
    }

    fn poll(&mut self, now: Duration) -> io::Result<Vec<PeerChange>> {
        let result = self.poll_inner(now);
        if result.is_err() {
            self.abort();
        }
        result
    }

    fn poll_inner(&mut self, now: Duration) -> io::Result<Vec<PeerChange>> {
        let tick = self
            .scheduler()?
            .tick(now)
            .map_err(|_| invalid("invalid discovery clock"))?;
        let mut changes = tick.changes;
        for action in tick.actions {
            self.send(action)?;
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
            if let IngressOutcome::Observed { observation, reply } = self
                .scheduler()?
                .receive(now, ingress, &bytes)
                .map_err(|_| invalid("discovery observation failed"))?
            {
                changes.extend(observation.changes);
                if let Some(action) = reply {
                    self.send(action)?;
                }
            }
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
        let transport = NativeUdp::bind(*selection)?;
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
    use lanlink_core::discovery_policy::{DISCOVERY_PORT, InterfaceAddress};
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
        second.identity.numbers = DiscoveryNumbers::new(u64::MAX - 1).unwrap();
        second.poll(Duration::ZERO).unwrap();
        assert!(second.poll(Duration::from_secs(30)).is_err());
        assert!(second.transport.revoked);
        assert_eq!(second.transport.sent.len(), 1);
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
