#![cfg(all(target_os = "windows", target_arch = "x86_64"))]

use lanlink_network::windows_route::{address_state, route};
use std::io;
use std::net::Ipv4Addr;

fn loopback() -> lanlink_core::discovery_policy::InterfaceSelection {
    lanlink_network::snapshot()
        .unwrap()
        .into_iter()
        .find(|row| row.interface.selection.address == Ipv4Addr::LOCALHOST)
        .unwrap()
        .interface
        .selection
}

#[test]
fn actual_ip_helper_address_state_matches_loopback_snapshot() {
    let local = loopback();
    let state = address_state(local).unwrap();
    assert_eq!(state.selection, local);
    assert!(state.interface_luid != 0);
    assert_eq!(state.dad_state, 4);
    assert!(state.valid_lifetime > 0);
    // Keep SkipAsSource and lifetime policy independent from DAD.
    assert_eq!(
        state.preferred(),
        !state.skip_as_source && state.preferred_lifetime > 0
    );
    let mut stale = local;
    stale.prefix = if local.prefix == 32 {
        31
    } else {
        local.prefix + 1
    };
    assert!(address_state(stale).is_err());
    stale = local;
    stale.index = u32::MAX;
    assert!(address_state(stale).err().unwrap().raw_os_error().is_some());
}

#[test]
fn actual_ip_helper_loopback_route_and_invalid_input() {
    let local = loopback();
    let state = address_state(local).unwrap();
    let result = route(local.address, local.address, local.index).unwrap();
    assert_eq!(result.destination, local.address);
    assert_eq!(result.interface_index, local.index);
    assert_eq!(result.interface_luid, state.interface_luid);
    assert_eq!(result.best_source, local.address);
    assert!(result.next_hop.is_unspecified());
    assert!(result.prefix_length <= 32);
    assert_eq!(
        route(local.address, local.address, 0).err().unwrap().kind(),
        io::ErrorKind::InvalidInput
    );
}
