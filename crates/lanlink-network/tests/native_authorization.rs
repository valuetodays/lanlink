#![cfg(all(
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "windows")
))]

use lanlink_core::discovery_policy::{DISCOVERY_PORT, DiscoveryAction, Ingress};
use lanlink_core::ipmsg_discovery::DiscoveryMode;
use lanlink_network::authorization::NativeAuthorization;
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};

#[test]
fn live_snapshot_default_denies_and_explicit_revocation_stays_closed() {
    let rows = lanlink_network::snapshot().unwrap();
    let loopback = rows
        .iter()
        .find(|row| row.interface.selection.address == Ipv4Addr::LOCALHOST)
        .unwrap()
        .interface
        .selection;
    assert!(NativeAuthorization::authorize(&[loopback]).is_err());
    let mut guard = NativeAuthorization::authorize(&[]).unwrap();
    let action = DiscoveryAction {
        interface: loopback,
        destination: SocketAddrV4::new(Ipv4Addr::BROADCAST, DISCOVERY_PORT),
        mode: DiscoveryMode::Entry,
    };
    let ingress = Ingress {
        interface_index: loopback.index,
        source: SocketAddrV4::new(Ipv4Addr::LOCALHOST, 12345),
        destination: SocketAddrV4::new(Ipv4Addr::LOCALHOST, DISCOVERY_PORT),
    };
    assert_eq!(
        guard.check_action(action).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    assert!(guard.check_ingress(ingress).unwrap().is_none());
    assert!(!guard.is_revoked());
    guard.revoke();
    assert!(guard.refresh().is_err());
    assert!(guard.check_action(action).is_err());
    assert!(guard.check_ingress(ingress).is_err());
}
