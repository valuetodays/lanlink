#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use lanlink_network::linux_route::{RouteKind, address_states, route};
use std::io;
use std::net::Ipv4Addr;

#[test]
fn actual_kernel_ipv4_state_agrees_with_loopback_snapshot() {
    let rows = lanlink_network::snapshot().unwrap();
    let local = rows
        .iter()
        .find(|row| row.interface.selection.address == Ipv4Addr::LOCALHOST)
        .unwrap()
        .interface
        .selection;
    let addresses = address_states().unwrap();
    let mut matches = addresses.iter().filter(|row| row.selection == local);
    let address = matches.next().unwrap();
    assert!(address.preferred());
    assert!(matches.next().is_none());
}

#[test]
fn actual_kernel_loopback_route_and_invalid_request() {
    let local = Ipv4Addr::LOCALHOST;
    let index = lanlink_network::snapshot()
        .unwrap()
        .into_iter()
        .find(|row| row.interface.selection.address == local)
        .unwrap()
        .interface
        .selection
        .index;
    let result = route(local, local, index).unwrap();
    assert_eq!(result.destination, local);
    assert_eq!(result.interface_index, index);
    assert_eq!(result.kind, RouteKind::Local);
    assert!(result.gateway.is_none());
    assert!(!result.complex_nexthop);
    assert_eq!(
        route(local, local, 0).err().unwrap().kind(),
        io::ErrorKind::InvalidInput
    );
}
