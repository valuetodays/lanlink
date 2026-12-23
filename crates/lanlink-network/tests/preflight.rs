//! Actual native snapshot, but no selected interface or network I/O.
use lanlink_core::discovery_policy::{DISCOVERY_PORT, DiscoveryAction, InterfaceSelection};
use lanlink_core::ipmsg_discovery::DiscoveryMode;
use lanlink_network::authorization::NativeAuthorization;
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};

#[test]
fn empty_native_authorization_cannot_preflight_any_discovery_action() {
    let mut guard = NativeAuthorization::authorize(&[]).unwrap();
    let action = DiscoveryAction {
        interface: InterfaceSelection {
            index: 7,
            address: Ipv4Addr::new(192, 0, 2, 10),
            prefix: 24,
        },
        destination: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 255), DISCOVERY_PORT),
        mode: DiscoveryMode::Entry,
    };
    assert_eq!(
        guard.preflight_action(action).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    guard.revoke();
    assert_eq!(
        guard.preflight_action(action).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    assert!(guard.is_revoked());
}
