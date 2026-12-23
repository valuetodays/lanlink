#![cfg(any(
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "windows", target_arch = "x86_64")
))]

use lanlink_core::discovery_policy::{AuthorizedInterfaces, MAX_SNAPSHOT_ADDRESSES};
use std::net::Ipv4Addr;

#[test]
fn real_native_snapshot_contains_loopback_without_authorizing_it() {
    let rows = lanlink_network::snapshot().expect("native IPv4 enumeration failed");
    assert!(rows.len() <= MAX_SNAPSHOT_ADDRESSES);
    assert!(rows.iter().all(|row| {
        row.interface.selection.index != 0
            && row.interface.selection.prefix <= 32
            && !row.adapter_id.is_empty()
    }));
    let loopback = rows
        .iter()
        .find(|row| row.interface.selection.address == Ipv4Addr::LOCALHOST)
        .expect("IPv4 loopback missing");
    assert!(!loopback.interface.broadcast_capable);
    let core_rows: Vec<_> = rows.iter().map(|row| row.interface).collect();
    assert!(AuthorizedInterfaces::select(&core_rows, &[loopback.interface.selection]).is_err());
    assert!(AuthorizedInterfaces::select(&core_rows, &[]).is_ok());
}
