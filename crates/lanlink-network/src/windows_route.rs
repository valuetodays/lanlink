//! Read-only Windows x86-64 IP Helper IPv4 observations.
//! No LAN socket, route mutation, send authorization or egress pinning.

use crate::invalid;
use lanlink_core::discovery_policy::InterfaceSelection;
use std::io;
use std::mem::{align_of, offset_of, size_of};
use std::net::Ipv4Addr;
use std::ptr;

const AF_INET: u16 = 2;
const DAD_PREFERRED: u32 = 4;

// SOCKADDR_INET is the IPv4/IPv6 union (28 bytes, alignment 4).
// Store only byte values so no C union, enum or BOOLEAN can introduce
// an invalid Rust representation. The IPv4 address is in network order.
#[repr(C, align(4))]
#[derive(Default)]
struct SockAddrInet {
    bytes: [u8; 28],
}

impl SockAddrInet {
    fn ipv4(address: Ipv4Addr) -> Self {
        let mut result = Self::default();
        result.bytes[..2].copy_from_slice(&AF_INET.to_ne_bytes());
        result.bytes[4..8].copy_from_slice(&address.octets());
        result
    }

    fn address(&self) -> io::Result<Ipv4Addr> {
        if u16::from_ne_bytes([self.bytes[0], self.bytes[1]]) != AF_INET {
            return Err(invalid("expected Windows IPv4 socket address"));
        }
        Ok(Ipv4Addr::new(
            self.bytes[4],
            self.bytes[5],
            self.bytes[6],
            self.bytes[7],
        ))
    }
}

// The explicitly padded x64 MSVC layouts follow netioapi.h. Enum and
// BOOLEAN fields remain integers; all storage is initialized before FFI.
#[repr(C)]
#[derive(Default)]
struct UnicastRow {
    address: SockAddrInet,
    pad1: [u8; 4],
    luid: u64,
    index: u32,
    prefix_origin: u32,
    suffix_origin: u32,
    valid_lifetime: u32,
    preferred_lifetime: u32,
    prefix: u8,
    skip_as_source: u8,
    pad2: [u8; 2],
    dad_state: u32,
    scope_id: u32,
    creation_timestamp: i64,
}

#[repr(C)]
#[derive(Default)]
struct AddressPrefix {
    address: SockAddrInet,
    length: u8,
    pad: [u8; 3],
}

#[repr(C)]
#[derive(Default)]
struct ForwardRow {
    luid: u64,
    index: u32,
    destination_prefix: AddressPrefix,
    next_hop: SockAddrInet,
    site_prefix_length: u8,
    pad: [u8; 3],
    valid_lifetime: u32,
    preferred_lifetime: u32,
    metric: u32,
    protocol: u32,
    loopback: u8,
    autoconfigure_address: u8,
    publish: u8,
    immortal: u8,
    age: u32,
    origin: u32,
}

const _: () = {
    assert!(size_of::<SockAddrInet>() == 28);
    assert!(align_of::<SockAddrInet>() == 4);
    assert!(size_of::<AddressPrefix>() == 32);
    assert!(offset_of!(AddressPrefix, length) == 28);
    assert!(size_of::<UnicastRow>() == 80);
    assert!(align_of::<UnicastRow>() == 8);
    assert!(offset_of!(UnicastRow, luid) == 32);
    assert!(offset_of!(UnicastRow, index) == 40);
    assert!(offset_of!(UnicastRow, valid_lifetime) == 52);
    assert!(offset_of!(UnicastRow, preferred_lifetime) == 56);
    assert!(offset_of!(UnicastRow, prefix) == 60);
    assert!(offset_of!(UnicastRow, skip_as_source) == 61);
    assert!(offset_of!(UnicastRow, dad_state) == 64);
    assert!(offset_of!(UnicastRow, creation_timestamp) == 72);
    assert!(size_of::<ForwardRow>() == 104);
    assert!(align_of::<ForwardRow>() == 8);
    assert!(offset_of!(ForwardRow, index) == 8);
    assert!(offset_of!(ForwardRow, destination_prefix) == 12);
    assert!(offset_of!(ForwardRow, next_hop) == 44);
    assert!(offset_of!(ForwardRow, valid_lifetime) == 76);
    assert!(offset_of!(ForwardRow, preferred_lifetime) == 80);
    assert!(offset_of!(ForwardRow, metric) == 84);
    assert!(offset_of!(ForwardRow, loopback) == 92);
    assert!(offset_of!(ForwardRow, origin) == 100);
};

#[link(name = "iphlpapi")]
unsafe extern "system" {
    fn GetUnicastIpAddressEntry(row: *mut UnicastRow) -> u32;
    fn GetBestRoute2(
        interface_luid: *mut u64,
        interface_index: u32,
        source: *const SockAddrInet,
        destination: *const SockAddrInet,
        address_sort_options: u32,
        best_route: *mut ForwardRow,
        best_source: *mut SockAddrInet,
    ) -> u32;
}

fn status(code: u32) -> io::Result<()> {
    if code == 0 {
        return Ok(());
    }
    Err(io::Error::from_raw_os_error(code as i32))
}

fn boolean(value: u8) -> io::Result<bool> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(invalid("invalid Windows IP Helper BOOLEAN")),
    }
}

fn explicit_address(address: Ipv4Addr) -> bool {
    !address.is_unspecified() && !address.is_multicast() && !address.is_broadcast()
}

/// Address state returned by IP Helper for one explicit local selection.
/// The LUID is opaque, process-local evidence, not a permanent identity.
/// Do not log this value or raw address information.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct AddressState {
    pub selection: InterfaceSelection,
    pub interface_luid: u64,
    pub dad_state: u32,
    pub skip_as_source: bool,
    pub preferred_lifetime: u32,
    pub valid_lifetime: u32,
}

impl AddressState {
    /// Conservative candidate only; no authorization or link-state proof.
    pub fn preferred(self) -> bool {
        self.dad_state == DAD_PREFERRED
            && !self.skip_as_source
            && self.preferred_lifetime > 0
            && self.valid_lifetime > 0
            && self.preferred_lifetime <= self.valid_lifetime
    }
}

fn decode_address(row: &UnicastRow, expected: InterfaceSelection) -> io::Result<AddressState> {
    let selection = InterfaceSelection {
        index: row.index,
        address: row.address.address()?,
        prefix: row.prefix,
    };
    if selection != expected
        || selection.index == 0
        || selection.prefix > 32
        || row.luid == 0
        || row.dad_state > DAD_PREFERRED
        || row.preferred_lifetime > row.valid_lifetime
    {
        return Err(invalid("invalid or changed Windows IPv4 address state"));
    }
    Ok(AddressState {
        selection,
        interface_luid: row.luid,
        dad_state: row.dad_state,
        skip_as_source: boolean(row.skip_as_source)?,
        preferred_lifetime: row.preferred_lifetime,
        valid_lifetime: row.valid_lifetime,
    })
}

/// Read the address state for an explicit snapshot row (not an enumeration).
/// A changed prefix or missing row is an error; no fallback to another adapter.
pub fn address_state(selection: InterfaceSelection) -> io::Result<AddressState> {
    if selection.index == 0 || selection.prefix > 32 || !explicit_address(selection.address) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "address query requires explicit IPv4 address, prefix and index",
        ));
    }
    let mut row = UnicastRow {
        address: SockAddrInet::ipv4(selection.address),
        index: selection.index,
        ..UnicastRow::default()
    };
    // SAFETY: initialized x64 row, LUID zero selects the explicit index;
    // the synchronous API writes only this row and retains no pointer.
    status(unsafe { GetUnicastIpAddressEntry(&mut row) })?;
    decode_address(&row, selection)
}

/// Read-only point-in-time best route result, not an egress guarantee.
/// Windows supplies a destination prefix, not the Linux rtnetlink route type.
/// A zero next hop alone does not distinguish a local from an on-link route.
pub struct RouteObservation {
    pub destination: Ipv4Addr,
    pub route_prefix: Ipv4Addr,
    pub prefix_length: u8,
    pub interface_index: u32,
    pub interface_luid: u64,
    pub best_source: Ipv4Addr,
    pub next_hop: Ipv4Addr,
    pub loopback: bool,
    pub valid_lifetime: u32,
    pub preferred_lifetime: u32,
    pub metric: u32,
    pub protocol: u32,
    pub origin: u32,
}

fn prefix_contains(prefix: Ipv4Addr, length: u8, destination: Ipv4Addr) -> bool {
    if length > 32 {
        return false;
    }
    let mask = u32::MAX.checked_shl(32 - u32::from(length)).unwrap_or(0);
    let prefix = u32::from(prefix);
    prefix & mask == prefix && u32::from(destination) & mask == prefix
}

fn decode_route(
    row: &ForwardRow,
    best_source: &SockAddrInet,
    destination: Ipv4Addr,
) -> io::Result<RouteObservation> {
    let prefix = row.destination_prefix.address.address()?;
    let length = row.destination_prefix.length;
    let source = best_source.address()?;
    let next_hop = row.next_hop.address()?;
    if row.index == 0
        || row.luid == 0
        || !prefix_contains(prefix, length, destination)
        || !explicit_address(source)
        || next_hop.is_multicast()
        || next_hop.is_broadcast()
        || row.preferred_lifetime > row.valid_lifetime
    {
        return Err(invalid("invalid Windows IPv4 route observation"));
    }
    // Validate all BOOLEAN fields, even those not exported.
    boolean(row.autoconfigure_address)?;
    boolean(row.publish)?;
    boolean(row.immortal)?;
    Ok(RouteObservation {
        destination,
        route_prefix: prefix,
        prefix_length: length,
        interface_index: row.index,
        interface_luid: row.luid,
        best_source: source,
        next_hop,
        loopback: boolean(row.loopback)?,
        valid_lifetime: row.valid_lifetime,
        preferred_lifetime: row.preferred_lifetime,
        metric: row.metric,
        protocol: row.protocol,
        origin: row.origin,
    })
}

/// Ask IP Helper for the best route using an explicit source and interface.
/// The returned source/index and LUID are observations to compare later.
/// No socket is opened; no packet or configuration change is made.
pub fn route(source: Ipv4Addr, destination: Ipv4Addr, index: u32) -> io::Result<RouteObservation> {
    if index == 0 || !explicit_address(source) || !explicit_address(destination) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "route query requires explicit IPv4 source, destination and index",
        ));
    }
    let source = SockAddrInet::ipv4(source);
    let destination_address = SockAddrInet::ipv4(destination);
    let mut row = ForwardRow::default();
    let mut best_source = SockAddrInet::default();
    // SAFETY: all x64 input/output storage is initialized and correctly
    // aligned. Null LUID selects the supplied index; options must be zero.
    // The synchronous API retains no pointers and allocates no caller table.
    status(unsafe {
        GetBestRoute2(
            ptr::null_mut(),
            index,
            &source,
            &destination_address,
            0,
            &mut row,
            &mut best_source,
        )
    })?;
    decode_route(&row, &best_source, destination)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selection() -> InterfaceSelection {
        InterfaceSelection {
            index: 7,
            address: Ipv4Addr::new(192, 0, 2, 10),
            prefix: 24,
        }
    }

    fn unicast() -> UnicastRow {
        let selection = selection();
        UnicastRow {
            address: SockAddrInet::ipv4(selection.address),
            index: selection.index,
            luid: 42,
            prefix: selection.prefix,
            preferred_lifetime: 60,
            valid_lifetime: 120,
            dad_state: DAD_PREFERRED,
            ..UnicastRow::default()
        }
    }

    fn forward() -> ForwardRow {
        ForwardRow {
            index: 7,
            luid: 42,
            destination_prefix: AddressPrefix {
                address: SockAddrInet::ipv4(Ipv4Addr::new(192, 0, 2, 0)),
                length: 24,
                ..AddressPrefix::default()
            },
            next_hop: SockAddrInet::ipv4(Ipv4Addr::UNSPECIFIED),
            preferred_lifetime: 60,
            valid_lifetime: 120,
            ..ForwardRow::default()
        }
    }

    #[test]
    fn exact_address_state_and_preferred_candidates() {
        let mut row = unicast();
        assert!(decode_address(&row, selection()).unwrap().preferred());
        for state in 0..DAD_PREFERRED {
            row.dad_state = state;
            assert!(!decode_address(&row, selection()).unwrap().preferred());
        }
        row.dad_state = DAD_PREFERRED;
        row.skip_as_source = 1;
        assert!(!decode_address(&row, selection()).unwrap().preferred());
        row.skip_as_source = 0;
        row.preferred_lifetime = 0;
        assert!(!decode_address(&row, selection()).unwrap().preferred());
    }

    #[test]
    fn rejects_changed_address_and_invalid_values() {
        let mut row = unicast();
        row.index = 8;
        assert!(decode_address(&row, selection()).is_err());
        row.index = 7;
        row.prefix = 25;
        assert!(decode_address(&row, selection()).is_err());
        row.prefix = 24;
        row.luid = 0;
        assert!(decode_address(&row, selection()).is_err());
        row.luid = 42;
        row.skip_as_source = 2;
        assert!(decode_address(&row, selection()).is_err());
        row.skip_as_source = 0;
        row.dad_state = 5;
        assert!(decode_address(&row, selection()).is_err());
        row.dad_state = DAD_PREFERRED;
        row.preferred_lifetime = 121;
        assert!(decode_address(&row, selection()).is_err());
        row.preferred_lifetime = 60;
        row.address.bytes[0] = 23;
        assert!(decode_address(&row, selection()).is_err());
    }

    #[test]
    fn route_exposes_prefix_source_and_next_hop_separately() {
        let mut row = forward();
        let destination = Ipv4Addr::new(192, 0, 2, 20);
        let source = SockAddrInet::ipv4(selection().address);
        let observation = decode_route(&row, &source, destination).unwrap();
        assert_eq!(observation.destination, destination);
        assert_eq!(observation.route_prefix, Ipv4Addr::new(192, 0, 2, 0));
        assert_eq!(observation.prefix_length, 24);
        assert_eq!(observation.best_source, selection().address);
        assert_eq!(observation.interface_index, 7);
        assert!(observation.next_hop.is_unspecified());
        row.next_hop = SockAddrInet::ipv4(Ipv4Addr::new(192, 0, 2, 1));
        row.loopback = 1;
        let observation = decode_route(&row, &source, destination).unwrap();
        assert_eq!(observation.next_hop, Ipv4Addr::new(192, 0, 2, 1));
        assert!(observation.loopback);
        assert!(prefix_contains(Ipv4Addr::UNSPECIFIED, 0, destination));
        assert!(prefix_contains(destination, 32, destination));
    }

    #[test]
    fn rejects_malformed_route_and_propagates_os_status() {
        let mut row = forward();
        let destination = Ipv4Addr::new(192, 0, 2, 20);
        let source = SockAddrInet::ipv4(selection().address);
        assert!(decode_route(&row, &source, Ipv4Addr::new(198, 51, 100, 10)).is_err());
        row.destination_prefix.length = 33;
        assert!(decode_route(&row, &source, destination).is_err());
        row.destination_prefix.length = 24;
        row.destination_prefix.address = SockAddrInet::ipv4(destination);
        assert!(decode_route(&row, &source, destination).is_err());
        row.destination_prefix.address = SockAddrInet::ipv4(Ipv4Addr::new(192, 0, 2, 0));
        row.index = 0;
        assert!(decode_route(&row, &source, destination).is_err());
        row.index = 7;
        row.publish = 2;
        assert!(decode_route(&row, &source, destination).is_err());
        row.publish = 0;
        assert!(decode_route(&row, &SockAddrInet::default(), destination).is_err());
        assert_eq!(status(1168).unwrap_err().raw_os_error(), Some(1168));
    }
}
