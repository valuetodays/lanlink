//! Read-only Linux x86-64 rtnetlink IPv4 observations.
//! No LAN socket, route mutation, permission to send or route pinning.

use crate::invalid;
use lanlink_core::discovery_policy::{InterfaceSelection, MAX_SNAPSHOT_ADDRESSES};
use std::ffi::{c_int, c_void};
use std::io;
use std::net::Ipv4Addr;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::{Duration, Instant};

const AF_NETLINK: c_int = 16;
const SOCK_RAW_CLOEXEC: c_int = 3 | 0x80000;
const SOL_SOCKET: c_int = 1;
const SO_RCVTIMEO: c_int = 20;
const SO_SNDTIMEO: c_int = 21;
const MSG_TRUNC: c_int = 0x20;
const AF_INET: u8 = 2;
const NLMSG_ERROR: u16 = 2;
const NLMSG_DONE: u16 = 3;
const NLM_F_REQUEST: u16 = 1;
const NLM_F_MULTI: u16 = 2;
const NLM_F_DUMP_INTR: u16 = 0x10;
const NLM_F_DUMP: u16 = 0x300;
const RTM_NEWADDR: u16 = 20;
const RTM_GETADDR: u16 = 22;
const RTM_NEWROUTE: u16 = 24;
const RTM_GETROUTE: u16 = 26;
const SEQ: u32 = 1;
const DATAGRAM_BYTES: usize = 65_536;
const MAX_DATAGRAMS: usize = 32;

#[repr(C)]
struct SockAddrNl {
    family: u16,
    pad: u16,
    pid: u32,
    groups: u32,
}

#[repr(C)]
struct TimeVal {
    seconds: i64,
    micros: i64,
}

const _: () = {
    assert!(std::mem::size_of::<SockAddrNl>() == 12);
    assert!(std::mem::size_of::<TimeVal>() == 16);
};

unsafe extern "C" {
    fn socket(domain: c_int, kind: c_int, protocol: c_int) -> c_int;
    fn bind(fd: c_int, address: *const c_void, len: u32) -> c_int;
    fn setsockopt(fd: c_int, level: c_int, name: c_int, value: *const c_void, len: u32) -> c_int;
    fn sendto(
        fd: c_int,
        buffer: *const c_void,
        len: usize,
        flags: c_int,
        address: *const c_void,
        address_len: u32,
    ) -> isize;
    fn recvfrom(
        fd: c_int,
        buffer: *mut c_void,
        len: usize,
        flags: c_int,
        address: *mut c_void,
        address_len: *mut u32,
    ) -> isize;
}

impl SockAddrNl {
    fn kernel() -> Self {
        Self {
            family: AF_NETLINK as u16,
            pad: 0,
            pid: 0,
            groups: 0,
        }
    }
}

fn open() -> io::Result<OwnedFd> {
    // SAFETY: NETLINK_ROUTE protocol 0, no raw IP socket.
    let fd = unsafe { socket(AF_NETLINK, SOCK_RAW_CLOEXEC, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful socket returns a new owned descriptor.
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let address = SockAddrNl::kernel();
    // SAFETY: initialized sockaddr_nl, pid zero requests an automatic local port.
    if unsafe { bind(fd.as_raw_fd(), (&address as *const SockAddrNl).cast(), 12) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let timeout = TimeVal {
        seconds: 1,
        micros: 0,
    };
    for option in [SO_RCVTIMEO, SO_SNDTIMEO] {
        // SAFETY: initialized x86-64 timeval; synchronous call.
        if unsafe {
            setsockopt(
                fd.as_raw_fd(),
                SOL_SOCKET,
                option,
                (&timeout as *const TimeVal).cast(),
                16,
            )
        } != 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(fd)
}

fn field<const N: usize>(bytes: &[u8], offset: usize) -> io::Result<[u8; N]> {
    bytes
        .get(offset..offset + N)
        .and_then(|part| part.try_into().ok())
        .ok_or_else(|| invalid("short rtnetlink field"))
}

fn word(bytes: &[u8], offset: usize) -> io::Result<u32> {
    Ok(u32::from_ne_bytes(field(bytes, offset)?))
}

fn half(bytes: &[u8], offset: usize) -> io::Result<u16> {
    Ok(u16::from_ne_bytes(field(bytes, offset)?))
}

fn aligned(length: usize) -> usize {
    (length + 3) & !3
}

fn attribute(request: &mut Vec<u8>, kind: u16, value: &[u8]) {
    let length = 4 + value.len();
    request.extend_from_slice(&(length as u16).to_ne_bytes());
    request.extend_from_slice(&kind.to_ne_bytes());
    request.extend_from_slice(value);
    request.resize(aligned(request.len()), 0);
}

fn request(kind: u16, flags: u16, body: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(16 + body.len());
    bytes.extend_from_slice(&((16 + body.len()) as u32).to_ne_bytes());
    bytes.extend_from_slice(&kind.to_ne_bytes());
    bytes.extend_from_slice(&(flags | NLM_F_REQUEST).to_ne_bytes());
    bytes.extend_from_slice(&SEQ.to_ne_bytes());
    bytes.extend_from_slice(&0u32.to_ne_bytes());
    bytes.extend_from_slice(body);
    bytes
}

struct Message<'a> {
    kind: u16,
    flags: u16,
    body: &'a [u8],
}

fn messages(mut bytes: &[u8]) -> io::Result<Vec<Message<'_>>> {
    let mut result = Vec::new();
    while !bytes.is_empty() {
        let length = word(bytes, 0)? as usize;
        if length < 16 || length > bytes.len() || aligned(length) > bytes.len() {
            return Err(invalid("invalid rtnetlink message length"));
        }
        let flags = half(bytes, 6)?;
        if word(bytes, 8)? != SEQ || flags & NLM_F_DUMP_INTR != 0 {
            return Err(invalid("rtnetlink sequence mismatch or interrupted dump"));
        }
        result.push(Message {
            kind: half(bytes, 4)?,
            flags,
            body: &bytes[16..length],
        });
        bytes = &bytes[aligned(length)..];
    }
    Ok(result)
}

fn attributes(mut bytes: &[u8]) -> io::Result<Vec<(u16, &[u8])>> {
    let mut result = Vec::new();
    while !bytes.is_empty() {
        let length = half(bytes, 0)? as usize;
        if length < 4 || length > bytes.len() || aligned(length) > bytes.len() {
            return Err(invalid("invalid rtnetlink attribute length"));
        }
        result.push((half(bytes, 2)?, &bytes[4..length]));
        bytes = &bytes[aligned(length)..];
    }
    Ok(result)
}

fn unique<T>(slot: &mut Option<T>, value: T) -> io::Result<()> {
    if slot.replace(value).is_some() {
        return Err(invalid("duplicate rtnetlink attribute"));
    }
    Ok(())
}

fn exact_word(bytes: &[u8]) -> io::Result<u32> {
    if bytes.len() != 4 {
        return Err(invalid("invalid rtnetlink integer attribute"));
    }
    word(bytes, 0)
}

fn ip(bytes: &[u8]) -> io::Result<Ipv4Addr> {
    if bytes.len() != 4 {
        return Err(invalid("invalid rtnetlink IPv4 attribute"));
    }
    Ok(Ipv4Addr::from(field::<4>(bytes, 0)?))
}

fn status(body: &[u8]) -> io::Result<()> {
    let value = i32::from_ne_bytes(field(body, 0)?);
    if value == 0 {
        return Ok(());
    }
    if let Some(errno) = value.checked_neg().filter(|value| *value > 0) {
        return Err(io::Error::from_raw_os_error(errno));
    }
    Err(invalid("invalid rtnetlink status"))
}

fn query<T>(
    request: &[u8],
    expected: u16,
    dump: bool,
    decode: fn(&[u8]) -> io::Result<T>,
) -> io::Result<Vec<T>> {
    let fd = open()?;
    let start = Instant::now();
    let kernel = SockAddrNl::kernel();
    // SAFETY: live FD, initialized request, only kernel destination (no groups).
    let sent = unsafe {
        sendto(
            fd.as_raw_fd(),
            request.as_ptr().cast(),
            request.len(),
            0,
            (&kernel as *const SockAddrNl).cast(),
            12,
        )
    };
    if sent < 0 {
        return Err(io::Error::last_os_error());
    }
    if sent as usize != request.len() {
        return Err(invalid("incomplete rtnetlink request"));
    }
    let mut buffer = vec![0; DATAGRAM_BYTES];
    let mut rows = Vec::new();
    for _ in 0..MAX_DATAGRAMS {
        if start.elapsed() >= Duration::from_secs(2) {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "rtnetlink deadline",
            ));
        }
        let mut sender = SockAddrNl::kernel();
        let mut sender_len = 12u32;
        // SAFETY: writable initialized buffers; MSG_TRUNC reports full size.
        let received = unsafe {
            recvfrom(
                fd.as_raw_fd(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                MSG_TRUNC,
                (&mut sender as *mut SockAddrNl).cast(),
                &mut sender_len,
            )
        };
        if received < 0 {
            return Err(io::Error::last_os_error());
        }
        if start.elapsed() >= Duration::from_secs(2) {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "rtnetlink deadline",
            ));
        }
        if received == 0
            || received as usize > buffer.len()
            || sender_len != 12
            || sender.family != AF_NETLINK as u16
            || sender.pid != 0
            || sender.groups != 0
        {
            return Err(invalid("invalid or truncated kernel netlink datagram"));
        }
        let records = messages(&buffer[..received as usize])?;
        let count = records.len();
        for (index, record) in records.into_iter().enumerate() {
            if record.kind == NLMSG_ERROR {
                status(record.body)?;
                return Err(invalid("unexpected rtnetlink acknowledgement"));
            }
            if record.kind == NLMSG_DONE && dump && index + 1 == count {
                status(record.body)?;
                return Ok(rows);
            }
            if record.kind != expected
                || (record.flags & NLM_F_MULTI != 0) != dump
                || rows.len() >= MAX_SNAPSHOT_ADDRESSES
            {
                return Err(invalid("unexpected or excessive rtnetlink records"));
            }
            rows.push(decode(record.body)?);
            if !dump {
                if count != 1 {
                    return Err(invalid("ambiguous rtnetlink route reply"));
                }
                return Ok(rows);
            }
        }
    }
    Err(invalid("rtnetlink datagram limit exceeded"))
}

/// IPv4 address state from the kernel, not a permanent interface identity.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct AddressState {
    pub selection: InterfaceSelection,
    pub flags: u32,
    pub preferred_lifetime: u32,
    pub valid_lifetime: u32,
}

impl AddressState {
    /// Conservative source-address candidate: exclude secondary, optimistic,
    /// DAD failed, deprecated and tentative; neither lifetime may be zero.
    /// Does not prove link state, authorization, routing or remote reachability.
    pub fn preferred(self) -> bool {
        self.flags & (0x01 | 0x04 | 0x08 | 0x20 | 0x40) == 0
            && self.preferred_lifetime > 0
            && self.valid_lifetime > 0
            && self.preferred_lifetime <= self.valid_lifetime
    }
}

fn decode_address(body: &[u8]) -> io::Result<AddressState> {
    let header = field::<8>(body, 0)?;
    let index = word(body, 4)?;
    if header[0] != AF_INET || header[1] > 32 || index == 0 {
        return Err(invalid("invalid IPv4 address record"));
    }
    let mut local = None;
    let mut address = None;
    let mut extended = None;
    let mut lifetime = None;
    for (kind, value) in attributes(&body[8..])? {
        match kind {
            1 => unique(&mut address, ip(value)?)?,
            2 => unique(&mut local, ip(value)?)?,
            6 => {
                if value.len() != 16 {
                    return Err(invalid("invalid IPv4 lifetime attribute"));
                }
                unique(&mut lifetime, (word(value, 0)?, word(value, 4)?))?;
            }
            8 => unique(&mut extended, exact_word(value)?)?,
            _ => {}
        }
    }
    // IFA_LOCAL is the local address. IFA_ADDRESS may describe a P2P peer.
    let local = local.ok_or_else(|| invalid("missing IPv4 local address"))?;
    let (preferred_lifetime, valid_lifetime) =
        lifetime.ok_or_else(|| invalid("missing IPv4 lifetime"))?;
    if address.is_none() || preferred_lifetime > valid_lifetime {
        return Err(invalid("invalid IPv4 address metadata"));
    }
    Ok(AddressState {
        selection: InterfaceSelection {
            index,
            address: local,
            prefix: header[1],
        },
        flags: extended.unwrap_or(u32::from(header[2])),
        preferred_lifetime,
        valid_lifetime,
    })
}

/// Read a bounded IPv4 address dump. No output is returned on interrupted dump.
pub fn address_states() -> io::Result<Vec<AddressState>> {
    let mut body = [0; 8];
    body[0] = AF_INET;
    query(
        &request(RTM_GETADDR, NLM_F_DUMP, &body),
        RTM_NEWADDR,
        true,
        decode_address,
    )
}

/// Actual route type; local routes are distinct from on-link unicast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteKind {
    Unicast,
    Local,
    Broadcast,
    Other(u8),
}

/// Point-in-time kernel route lookup. This is not an egress guarantee.
/// Source and preferred source are separate attributes; either can be absent.
pub struct RouteObservation {
    pub destination: Ipv4Addr,
    pub interface_index: u32,
    pub source: Option<Ipv4Addr>,
    pub preferred_source: Option<Ipv4Addr>,
    pub gateway: Option<Ipv4Addr>,
    pub kind: RouteKind,
    pub complex_nexthop: bool,
}

fn decode_route(body: &[u8]) -> io::Result<RouteObservation> {
    let header = field::<12>(body, 0)?;
    if header[0] != AF_INET || header[1] != 32 || header[2] > 32 {
        return Err(invalid("invalid IPv4 route record"));
    }
    let mut destination = None;
    let mut index = None;
    let mut source = None;
    let mut preferred_source = None;
    let mut gateway = None;
    let mut complex_nexthop = false;
    for (kind, value) in attributes(&body[12..])? {
        // Attribute flag bits may be set on nested encapsulation values.
        if matches!(kind & 0x3fff, 9 | 18 | 19 | 21 | 22 | 30) {
            complex_nexthop = true;
            continue;
        }
        match kind {
            1 => unique(&mut destination, ip(value)?)?,
            2 => unique(&mut source, ip(value)?)?,
            4 => unique(&mut index, exact_word(value)?)?,
            5 => unique(&mut gateway, ip(value)?)?,
            7 => unique(&mut preferred_source, ip(value)?)?,
            _ => {}
        }
    }
    Ok(RouteObservation {
        destination: destination.ok_or_else(|| invalid("missing route destination"))?,
        interface_index: index
            .filter(|index| *index != 0)
            .ok_or_else(|| invalid("missing route output interface"))?,
        source,
        preferred_source,
        gateway,
        kind: match header[7] {
            1 => RouteKind::Unicast,
            2 => RouteKind::Local,
            3 => RouteKind::Broadcast,
            kind => RouteKind::Other(kind),
        },
        complex_nexthop,
    })
}

/// Read the kernel's route for an explicit source, destination and output index.
/// No UDP packet is sent, and no routing entry is modified. This lookup does
/// not include every socket option or flow selector used by future transport.
pub fn route(source: Ipv4Addr, destination: Ipv4Addr, index: u32) -> io::Result<RouteObservation> {
    if index == 0 || source.is_unspecified() || destination.is_unspecified() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "route query requires explicit IPv4 source, destination and index",
        ));
    }
    let mut body = vec![0; 12];
    body[0] = AF_INET;
    body[1] = 32;
    body[2] = 32;
    attribute(&mut body, 1, &destination.octets());
    attribute(&mut body, 2, &source.octets());
    attribute(&mut body, 4, &index.to_ne_bytes());
    let mut rows = query(
        &request(RTM_GETROUTE, 0, &body),
        RTM_NEWROUTE,
        false,
        decode_route,
    )?;
    let observation = rows.pop().ok_or_else(|| invalid("missing route reply"))?;
    if observation.destination != destination {
        return Err(invalid("route destination mismatch"));
    }
    Ok(observation)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr() -> Vec<u8> {
        let mut body = vec![AF_INET, 24, 0, 0, 7, 0, 0, 0];
        attribute(&mut body, 1, &[192, 0, 2, 99]);
        attribute(&mut body, 2, &[192, 0, 2, 10]);
        let mut lifetime = vec![0; 16];
        lifetime[..4].copy_from_slice(&60u32.to_ne_bytes());
        lifetime[4..8].copy_from_slice(&120u32.to_ne_bytes());
        attribute(&mut body, 6, &lifetime);
        body
    }

    fn route_body() -> Vec<u8> {
        let mut body = vec![0; 12];
        body[0] = AF_INET;
        body[1] = 32;
        body[7] = 1;
        attribute(&mut body, 1, &[192, 0, 2, 11]);
        attribute(&mut body, 4, &7u32.to_ne_bytes());
        attribute(&mut body, 7, &[192, 0, 2, 10]);
        body
    }

    #[test]
    fn address_local_not_peer_and_extended_flags() {
        let mut body = addr();
        let row = decode_address(&body).unwrap();
        assert_eq!(row.selection.address, Ipv4Addr::new(192, 0, 2, 10));
        assert!(row.preferred());
        attribute(&mut body, 8, &0x40u32.to_ne_bytes());
        assert!(!decode_address(&body).unwrap().preferred());
        attribute(&mut body, 8, &0u32.to_ne_bytes());
        assert!(decode_address(&body).is_err());
    }

    #[test]
    fn rejects_bad_address_and_unusable_lifetimes() {
        let mut body = addr();
        body[1] = 33;
        assert!(decode_address(&body).is_err());
        assert!(decode_address(&addr()[..12]).is_err());
        let mut row = decode_address(&addr()).unwrap();
        for flag in [1, 4, 8, 32, 64] {
            row.flags = flag;
            assert!(!row.preferred());
        }
        row.flags = 0;
        row.preferred_lifetime = 0;
        assert!(!row.preferred());
        row.preferred_lifetime = 121;
        assert!(!row.preferred());
    }

    #[test]
    fn route_distinguishes_gateway_and_complex_nexthop() {
        let mut body = route_body();
        let row = decode_route(&body).unwrap();
        assert_eq!(row.kind, RouteKind::Unicast);
        assert_eq!(row.interface_index, 7);
        assert!(row.gateway.is_none() && !row.complex_nexthop);
        attribute(&mut body, 5, &[192, 0, 2, 1]);
        attribute(&mut body, 30, &5u32.to_ne_bytes());
        attribute(&mut body, 0x8000 | 22, &[]);
        let row = decode_route(&body).unwrap();
        assert_eq!(row.gateway, Some(Ipv4Addr::new(192, 0, 2, 1)));
        assert!(row.complex_nexthop);
        attribute(&mut body, 4, &8u32.to_ne_bytes());
        assert!(decode_route(&body).is_err());
    }

    #[test]
    fn rejects_bad_route_and_message_framing() {
        assert!(decode_route(&route_body()[..12]).is_err());
        let mut body = route_body();
        body[1] = 24;
        assert!(decode_route(&body).is_err());
        let mut packet = request(RTM_NEWROUTE, 0, &route_body());
        assert_eq!(messages(&packet).unwrap().len(), 1);
        packet[8] ^= 1;
        assert!(messages(&packet).is_err());
        packet[8] ^= 1;
        packet[6] |= NLM_F_DUMP_INTR as u8;
        assert!(messages(&packet).is_err());
        assert!(messages(&packet[..15]).is_err());
        assert!(attributes(&[3, 0, 1, 0]).is_err());
        assert!(status(&(-22i32).to_ne_bytes()).is_err());
    }
}
