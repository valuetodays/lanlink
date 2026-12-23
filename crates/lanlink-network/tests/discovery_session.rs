#![cfg(any(
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "windows", target_arch = "x86_64"),
))]

use lanlink_network::{discovery_session::DiscoverySession, snapshot};
use std::net::Ipv4Addr;

#[test]
fn explicit_native_localhost_cannot_start_discovery_session() {
    let selection = snapshot()
        .unwrap()
        .into_iter()
        .find(|row| row.interface.selection.address == Ipv4Addr::LOCALHOST)
        .unwrap()
        .interface
        .selection;
    assert!(DiscoverySession::bind(&[selection], b"synthetic", b"host", 1).is_err());
}
