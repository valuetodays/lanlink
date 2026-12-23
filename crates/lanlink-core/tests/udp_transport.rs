//! Real IPv4 loopback sockets, no external network or fixed test port.

use lanlink_core::ipmsg_discovery::{DiscoveryEnvelope, MAX_DATAGRAM_BYTES};
use lanlink_core::peer_table::{ChangeKind, PeerPolicy, PeerState, PeerTable};
use lanlink_core::udp_transport::{Datagram, MAX_RECEIVE_WAIT, ReceiveOutcome, UdpTransport};
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(3);

fn local(port: u16) -> SocketAddrV4 {
    SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)
}

fn transport() -> UdpTransport {
    UdpTransport::bind(local(0)).unwrap()
}

fn receive(socket: &mut UdpTransport) -> ReceiveOutcome {
    socket.receive(WAIT, &AtomicBool::new(false)).unwrap()
}

fn expect_datagram(socket: &mut UdpTransport, source: SocketAddrV4, bytes: &[u8]) {
    assert_eq!(
        receive(socket),
        ReceiveOutcome::Datagram(Datagram {
            source,
            bytes: bytes.to_vec()
        })
    );
}

#[test]
fn two_sockets_exchange_exact_bytes_and_source() {
    let mut a = transport();
    let mut b = transport();
    assert_ne!(a.local_addr(), b.local_addr());
    assert_ne!(a.local_addr().port(), 0);
    assert_eq!(*a.local_addr().ip(), Ipv4Addr::LOCALHOST);
    a.send_to(b"first\0\xff", b.local_addr()).unwrap();
    expect_datagram(&mut b, a.local_addr(), b"first\0\xff");
    b.send_to(b"reply", a.local_addr()).unwrap();
    expect_datagram(&mut a, b.local_addr(), b"reply");
}

#[test]
fn separate_datagrams_keep_boundaries_including_empty_and_maximum() {
    let a = transport();
    let mut b = transport();
    let max = vec![0x5a; MAX_DATAGRAM_BYTES];
    for bytes in [b"".as_slice(), b"a", max.as_slice(), b"tail"] {
        a.send_to(bytes, b.local_addr()).unwrap();
        expect_datagram(&mut b, a.local_addr(), bytes);
    }
    assert_eq!(
        b.receive(Duration::from_millis(100), &AtomicBool::new(false))
            .unwrap(),
        ReceiveOutcome::Timeout
    );
}

#[test]
fn oversized_valid_prefix_is_rejected_and_next_datagram_survives() {
    let raw = UdpSocket::bind(local(0)).unwrap();
    raw.set_write_timeout(Some(WAIT)).unwrap();
    let mut b = transport();
    let source = match raw.local_addr().unwrap() {
        std::net::SocketAddr::V4(addr) => addr,
        _ => panic!("expected IPv4"),
    };
    for size in [MAX_DATAGRAM_BYTES + 1, 32_768, 65_507] {
        let mut bytes = b"1:42:synthetic:host:1:".to_vec();
        bytes.resize(size, b'x');
        // The first 8192 bytes alone would parse as a valid envelope.
        assert!(DiscoveryEnvelope::parse(&bytes[..MAX_DATAGRAM_BYTES]).is_ok());
        assert_eq!(raw.send_to(&bytes, b.local_addr()).unwrap(), size);
        assert_eq!(
            receive(&mut b),
            ReceiveOutcome::Oversized {
                source,
                bytes: size
            }
        );
    }
    let valid = b"1:43:synthetic:host:1:ok";
    raw.send_to(valid, b.local_addr()).unwrap();
    expect_datagram(&mut b, source, valid);
}

#[test]
fn invalid_bind_destination_size_and_timeout_are_rejected() {
    for ip in [
        Ipv4Addr::UNSPECIFIED,
        Ipv4Addr::BROADCAST,
        Ipv4Addr::new(192, 0, 2, 1),
    ] {
        let error = UdpTransport::bind(SocketAddrV4::new(ip, 0)).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }
    let a = transport();
    let mut b = transport();
    for dest in [
        local(0),
        SocketAddrV4::new(Ipv4Addr::BROADCAST, 2425),
        SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 2425),
    ] {
        assert_eq!(
            a.send_to(b"x", dest).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }
    assert_eq!(
        a.send_to(&vec![0; MAX_DATAGRAM_BYTES + 1], b.local_addr())
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidInput
    );
    assert_eq!(
        b.receive(
            MAX_RECEIVE_WAIT + Duration::from_secs(1),
            &AtomicBool::new(false)
        )
        .unwrap_err()
        .kind(),
        io::ErrorKind::InvalidInput
    );
    assert_eq!(
        b.receive(Duration::from_millis(100), &AtomicBool::new(false))
            .unwrap(),
        ReceiveOutcome::Timeout
    );
}

#[test]
fn idle_timeout_and_zero_wait_are_distinct_from_empty_payload() {
    let a = transport();
    let mut b = transport();
    let cancelled = AtomicBool::new(false);
    let started = Instant::now();
    assert_eq!(
        b.receive(Duration::from_millis(120), &cancelled).unwrap(),
        ReceiveOutcome::Timeout
    );
    assert!(started.elapsed() >= Duration::from_millis(100));
    assert!(started.elapsed() < WAIT);
    assert_eq!(
        b.receive(Duration::from_micros(200), &cancelled).unwrap(),
        ReceiveOutcome::Timeout
    );
    a.send_to(b"", b.local_addr()).unwrap();
    assert_eq!(
        b.receive(Duration::ZERO, &cancelled).unwrap(),
        ReceiveOutcome::Timeout
    );
    expect_datagram(&mut b, a.local_addr(), b"");
}

#[test]
fn cooperative_cancellation_and_socket_reuse() {
    let a = transport();
    let mut b = transport();
    let cancelled = AtomicBool::new(true);
    assert_eq!(
        b.receive(WAIT, &cancelled).unwrap(),
        ReceiveOutcome::Cancelled
    );
    cancelled.store(false, Ordering::Release);
    let started = Instant::now();
    thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(Duration::from_millis(75));
            cancelled.store(true, Ordering::Release);
        });
        assert_eq!(
            b.receive(WAIT, &cancelled).unwrap(),
            ReceiveOutcome::Cancelled
        );
    });
    assert!(started.elapsed() < WAIT);
    cancelled.store(false, Ordering::Release);
    a.send_to(b"still open", b.local_addr()).unwrap();
    expect_datagram(&mut b, a.local_addr(), b"still open");
}

#[test]
fn bind_conflict_and_drop_release_port() {
    let a = transport();
    let address = a.local_addr();
    let error = UdpTransport::bind(address).err().unwrap();
    assert_eq!(error.kind(), io::ErrorKind::AddrInUse);
    drop(a);
    let mut rebound = UdpTransport::bind(address).unwrap();
    let sender = transport();
    sender.send_to(b"rebound", address).unwrap();
    expect_datagram(&mut rebound, sender.local_addr(), b"rebound");
}

#[test]
fn actual_received_discovery_updates_peer_table() {
    let a = transport();
    let mut b = transport();
    let mut table = PeerTable::new(PeerPolicy::default()).unwrap();
    for (number, command, kind, state) in [
        (1, 1, ChangeKind::Discovered, PeerState::Online),
        (2, 2, ChangeKind::Offline, PeerState::Offline),
    ] {
        let wire = DiscoveryEnvelope {
            packet_number: number,
            sender_name: b"synthetic",
            sender_host: b"test-host",
            command,
            extension: b"",
        }
        .encode()
        .unwrap();
        a.send_to(&wire, b.local_addr()).unwrap();
        let ReceiveOutcome::Datagram(datagram) = receive(&mut b) else {
            panic!("expected complete datagram");
        };
        let result = table
            .observe(
                Duration::from_secs(number),
                1,
                datagram.source,
                &datagram.bytes,
            )
            .unwrap();
        assert_eq!(result.changes.len(), 1);
        assert_eq!(result.changes[0].kind, kind);
        assert_eq!(result.changes[0].key.endpoint, a.local_addr());
        assert_eq!(table.peers().values().next().unwrap().state, state);
    }
}
