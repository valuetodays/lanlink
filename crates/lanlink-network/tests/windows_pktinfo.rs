#![cfg(all(target_os = "windows", target_arch = "x86_64"))]

use lanlink_core::ipmsg_discovery::MAX_DATAGRAM_BYTES;
use lanlink_network::windows_udp::{ReceivedPacket, WindowsLoopbackUdp};
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::thread;
use std::time::{Duration, Instant};

fn index() -> u32 {
    lanlink_network::snapshot()
        .unwrap()
        .into_iter()
        .find(|row| row.interface.selection.address == Ipv4Addr::LOCALHOST)
        .unwrap()
        .interface
        .selection
        .index
}

fn local(port: u16) -> SocketAddrV4 {
    SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)
}

fn wait_packet(socket: &mut WindowsLoopbackUdp) -> io::Result<ReceivedPacket> {
    let start = Instant::now();
    loop {
        if let Some(packet) = socket.try_receive()? {
            return Ok(packet);
        }
        if start.elapsed() >= Duration::from_secs(2) {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "loopback test timeout",
            ));
        }
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn native_wsasendmsg_wsarecvmsg_reports_actual_scope_and_preserves_boundaries() {
    let index = index();
    let mut first = WindowsLoopbackUdp::bind(local(0), index).unwrap();
    let mut second = WindowsLoopbackUdp::bind(local(0), index).unwrap();
    assert!(second.try_receive().unwrap().is_none());
    for bytes in [vec![], b"synthetic".to_vec(), vec![42; MAX_DATAGRAM_BYTES]] {
        first.send_to(index, &bytes, second.local_addr()).unwrap();
        let packet = wait_packet(&mut second).unwrap();
        assert_eq!(packet.ingress.interface_index, index);
        assert_eq!(packet.ingress.destination, second.local_addr());
        assert_eq!(packet.ingress.source, first.local_addr());
        assert_eq!(packet.bytes, bytes);
    }
    second.send_to(index, b"reply", first.local_addr()).unwrap();
    let packet = wait_packet(&mut first).unwrap();
    assert_eq!(packet.ingress.interface_index, index);
    assert_eq!(packet.ingress.destination, first.local_addr());
    assert_eq!(packet.ingress.source, second.local_addr());
    assert_eq!(packet.bytes, b"reply");
}

#[test]
fn rejects_outside_scope_without_sending_and_releases_port() {
    let index = index();
    assert!(WindowsLoopbackUdp::bind(local(0), 0).is_err());
    assert!(WindowsLoopbackUdp::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0), index).is_err());
    let sender = WindowsLoopbackUdp::bind(local(0), index).unwrap();
    let mut receiver = WindowsLoopbackUdp::bind(local(0), index).unwrap();
    let target = receiver.local_addr();
    for destination in [
        local(0),
        SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), target.port()),
        SocketAddrV4::new(Ipv4Addr::BROADCAST, target.port()),
    ] {
        assert!(sender.send_to(index, b"reject", destination).is_err());
    }
    assert!(sender.send_to(0, b"reject", target).is_err());
    assert!(
        sender
            .send_to(index, &vec![0; MAX_DATAGRAM_BYTES + 1], target)
            .is_err()
    );
    assert!(receiver.try_receive().unwrap().is_none());
    assert_eq!(
        WindowsLoopbackUdp::bind(target, index)
            .err()
            .unwrap()
            .kind(),
        io::ErrorKind::AddrInUse
    );
    drop(receiver);
    let recovered = WindowsLoopbackUdp::bind(target, index).unwrap();
    assert_eq!(recovered.local_addr(), target);
}

#[test]
fn oversized_native_receive_is_consumed_without_partial_delivery() {
    let index = index();
    let mut receiver = WindowsLoopbackUdp::bind(local(0), index).unwrap();
    let raw = UdpSocket::bind(local(0)).unwrap();
    raw.send_to(&vec![17; MAX_DATAGRAM_BYTES + 1], receiver.local_addr())
        .unwrap();
    assert_eq!(
        wait_packet(&mut receiver).err().unwrap().kind(),
        io::ErrorKind::InvalidData
    );
    raw.send_to(b"next", receiver.local_addr()).unwrap();
    let packet = wait_packet(&mut receiver).unwrap();
    assert_eq!(packet.ingress.interface_index, index);
    assert_eq!(packet.ingress.destination, receiver.local_addr());
    assert_eq!(packet.bytes, b"next");
}
