#![cfg(all(target_os = "windows", target_arch = "x86_64"))]

use lanlink_core::discovery_policy::InterfaceSelection;
use lanlink_network::{snapshot, windows_udp::WindowsScopedUdp};
use std::net::Ipv4Addr;

#[test]
fn public_scoped_bind_rejects_loopback_and_invalid_index() {
    let selection = snapshot()
        .unwrap()
        .into_iter()
        .find(|row| row.interface.selection.address == Ipv4Addr::LOCALHOST)
        .unwrap()
        .interface
        .selection;
    assert!(WindowsScopedUdp::bind(selection).is_err());
    assert!(
        WindowsScopedUdp::bind(InterfaceSelection {
            index: 0,
            address: Ipv4Addr::new(192, 0, 2, 10),
            prefix: 24,
        })
        .is_err()
    );
}
