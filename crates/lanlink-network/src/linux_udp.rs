//! Linux x86-64 glibc IPv4 IP_PKTINFO transport.
//! Explicit device-bound discovery adapter; not wired to Daemon.
use crate::authorization::NativeAuthorization;
use crate::{invalid, snapshot};
use lanlink_core::discovery_policy::{
    DISCOVERY_PORT, DiscoveryAction, Ingress, InterfaceSelection, Subnet,
};
use lanlink_core::ipmsg_discovery::{DiscoveryEnvelope, DiscoveryMode, MAX_DATAGRAM_BYTES};
use lanlink_core::ipmsg_text::TextEnvelope;
use std::ffi::{c_int, c_uint, c_void};
use std::io;
use std::mem::{offset_of, size_of};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

const AF_INET: u16 = 2;
const IPPROTO_IP: c_int = 0;
const SOL_SOCKET: c_int = 1;
const SO_BINDTOIFINDEX: c_int = 62;
const SOCK_DGRAM: c_int = 2;
const SOCK_NONBLOCK: c_int = 0x800;
const SOCK_CLOEXEC: c_int = 0x80000;
const MSG_DONTROUTE: c_int = 4;
const IP_PKTINFO: c_int = 8;
const MSG_CTRUNC: c_int = 0x08;
const MSG_TRUNC: c_int = 0x20;
const RECEIVE_BUFFER_BYTES: usize = 65_535;
const CONTROL_LEN: usize = 28; // CMSG_LEN(sizeof(in_pktinfo))
const CONTROL_SPACE: usize = 32; // CMSG_SPACE(sizeof(in_pktinfo))

#[repr(C, align(4))]
#[derive(Default)]
struct SockAddrIn {
    family: u16,
    port: u16,
    address: [u8; 4],
    padding: [u8; 8],
}

impl SockAddrIn {
    fn from_v4(addr: SocketAddrV4) -> Self {
        Self {
            family: AF_INET,
            port: addr.port().to_be(),
            address: addr.ip().octets(),
            padding: [0; 8],
        }
    }
}

#[repr(C)]
struct IoVec {
    base: *mut c_void,
    len: usize,
}

#[repr(C)]
struct MsgHdr {
    name: *mut c_void,
    name_len: c_uint,
    iov: *mut IoVec,
    iov_len: usize,
    control: *mut c_void,
    control_len: usize,
    flags: c_int,
}

// Exactly one aligned cmsghdr and in_pktinfo, including trailing CMSG
// alignment padding. All fields are initialized integer/byte values.
#[repr(C)]
#[derive(Default)]
struct Control {
    len: usize,
    level: c_int,
    kind: c_int,
    index: c_uint,
    spec_dst: [u8; 4],
    addr: [u8; 4],
    padding: [u8; 4],
}

const _: () = {
    assert!(size_of::<SockAddrIn>() == 16);
    assert!(size_of::<IoVec>() == 16);
    assert!(size_of::<MsgHdr>() == 56);
    assert!(offset_of!(MsgHdr, control_len) == 40);
    assert!(offset_of!(MsgHdr, flags) == 48);
    assert!(size_of::<Control>() == CONTROL_SPACE);
    assert!(offset_of!(Control, index) == 16);
    assert!(offset_of!(Control, addr) == 24);
    assert!(offset_of!(Control, padding) == CONTROL_LEN);
};

unsafe extern "C" {
    fn socket(domain: c_int, kind: c_int, protocol: c_int) -> c_int;
    fn bind(fd: c_int, address: *const c_void, len: c_uint) -> c_int;
    fn getsockopt(
        fd: c_int,
        level: c_int,
        name: c_int,
        value: *mut c_void,
        len: *mut c_uint,
    ) -> c_int;
    fn setsockopt(fd: c_int, level: c_int, name: c_int, value: *const c_void, len: c_uint)
    -> c_int;
    fn recvmsg(fd: c_int, message: *mut MsgHdr, flags: c_int) -> isize;
    fn sendmsg(fd: c_int, message: *const MsgHdr, flags: c_int) -> isize;
}

fn input(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn set_int(socket: &UdpSocket, level: c_int, name: c_int, value: c_int) -> io::Result<()> {
    // SAFETY: live FD and initialized integer; the kernel retains no pointer.
    if unsafe {
        setsockopt(
            socket.as_raw_fd(),
            level,
            name,
            (&value as *const c_int).cast(),
            size_of::<c_int>() as c_uint,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn verify_device(socket: &UdpSocket, index: u32) -> io::Result<()> {
    let mut actual: c_int = 0;
    let mut len = size_of::<c_int>() as c_uint;
    // SAFETY: live FD, correctly sized writable integer and length.
    if unsafe {
        getsockopt(
            socket.as_raw_fd(),
            SOL_SOCKET,
            SO_BINDTOIFINDEX,
            (&mut actual as *mut c_int).cast(),
            &mut len,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    if len as usize != size_of::<c_int>() || actual <= 0 || actual as u32 != index {
        return Err(invalid("UDP device binding mismatch"));
    }
    Ok(())
}

// Bind the kernel device *before* any address/port bind. No reuse or fallback.
// Only private callers can select wildcard/port zero for their respective scope.
fn bind_device(address: SocketAddrV4, index: u32, broadcast: bool) -> io::Result<UdpSocket> {
    let device = c_int::try_from(index).map_err(|_| input("invalid UDP device index"))?;
    if device <= 0 {
        return Err(input("invalid UDP device index"));
    }
    // SAFETY: valid IPv4 datagram parameters; successful FD immediately owned.
    let fd = unsafe {
        socket(
            c_int::from(AF_INET),
            SOCK_DGRAM | SOCK_NONBLOCK | SOCK_CLOEXEC,
            0,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: this fresh FD has a single owner; every error drops it.
    let socket = UdpSocket::from(unsafe { OwnedFd::from_raw_fd(fd) });
    set_int(&socket, SOL_SOCKET, SO_BINDTOIFINDEX, device)?;
    verify_device(&socket, index)?;
    set_int(&socket, IPPROTO_IP, IP_PKTINFO, 1)?;
    socket.set_broadcast(broadcast)?;
    let native = SockAddrIn::from_v4(address);
    // SAFETY: live FD and initialized sockaddr_in of the exact ABI size.
    if unsafe {
        bind(
            socket.as_raw_fd(),
            (&native as *const SockAddrIn).cast(),
            size_of::<SockAddrIn>() as c_uint,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    verify_device(&socket, index)?;
    Ok(socket)
}

fn loopback_identity(index: u32) -> io::Result<Vec<u8>> {
    if index == 0 || index > i32::MAX as u32 {
        return Err(input("invalid IPv4 interface index"));
    }
    let rows = snapshot()?;
    let mut matches = rows
        .into_iter()
        .filter(|row| row.interface.selection.address == Ipv4Addr::LOCALHOST);
    let row = matches
        .next()
        .ok_or_else(|| input("loopback interface unavailable"))?;
    if matches.next().is_some()
        || row.interface.selection.index != index
        || !row.interface.up
        || row.interface.broadcast_capable
    {
        return Err(input("loopback interface selection invalid"));
    }
    Ok(row.adapter_id)
}

fn message(name: &mut SockAddrIn, iov: &mut IoVec, control: &mut Control) -> MsgHdr {
    MsgHdr {
        name: (name as *mut SockAddrIn).cast(),
        name_len: size_of::<SockAddrIn>() as c_uint,
        iov,
        iov_len: 1,
        control: (control as *mut Control).cast(),
        control_len: CONTROL_SPACE,
        flags: 0,
    }
}

#[cfg(test)]
fn decode_ingress(
    msg: &MsgHdr,
    name: &SockAddrIn,
    control: &Control,
    local: SocketAddrV4,
    index: u32,
) -> io::Result<Ingress> {
    let ingress = decode_metadata(msg, name, control, local.port())?;
    check_loopback(ingress, local, index)
}

fn check_loopback(ingress: Ingress, local: SocketAddrV4, index: u32) -> io::Result<Ingress> {
    if ingress.interface_index != index
        || ingress.destination != local
        || *ingress.source.ip() != Ipv4Addr::LOCALHOST
        || ingress.source.port() == 0
    {
        return Err(invalid("UDP packet outside loopback scope"));
    }
    Ok(ingress)
}

fn decode_metadata(
    msg: &MsgHdr,
    name: &SockAddrIn,
    control: &Control,
    port: u16,
) -> io::Result<Ingress> {
    if msg.flags & (MSG_TRUNC | MSG_CTRUNC) != 0 {
        return Err(invalid("truncated UDP data or control"));
    }
    if msg.name_len as usize != size_of::<SockAddrIn>() || name.family != AF_INET {
        return Err(invalid("invalid IPv4 source address"));
    }
    // With only IP_PKTINFO enabled, accept exactly one complete cmsg.
    // Missing, extra, malformed or truncated metadata is never guessed.
    if !(CONTROL_LEN..=CONTROL_SPACE).contains(&msg.control_len)
        || control.len != CONTROL_LEN
        || control.level != IPPROTO_IP
        || control.kind != IP_PKTINFO
        || control.index == 0
    {
        return Err(invalid("invalid IPv4 packet metadata"));
    }
    let source = SocketAddrV4::new(Ipv4Addr::from(name.address), u16::from_be(name.port));
    // ipi_addr is the destination in the packet header; ipi_spec_dst
    // is a preferred local reply source, not a substitute for ipi_addr.
    let destination = SocketAddrV4::new(Ipv4Addr::from(control.addr), port);
    Ok(Ingress {
        interface_index: control.index,
        source,
        destination,
    })
}

/// A complete datagram and actual kernel-provided ingress metadata.
pub struct ReceivedPacket {
    pub ingress: Ingress,
    pub bytes: Vec<u8>,
}

/// Nonblocking native UDP transport limited to explicitly selected IPv4
/// localhost. This is not the production discovery authorization API.
pub struct LinuxLoopbackUdp {
    socket: UdpSocket,
    local: SocketAddrV4,
    index: u32,
    identity: Vec<u8>,
    buffer: Vec<u8>,
}

impl LinuxLoopbackUdp {
    /// Binds only 127.0.0.1; port zero requests an ephemeral OS port.
    pub fn bind(address: SocketAddrV4, index: u32) -> io::Result<Self> {
        if *address.ip() != Ipv4Addr::LOCALHOST {
            return Err(input("native UDP bind requires localhost"));
        }
        let identity = loopback_identity(index)?;
        let socket = bind_device(address, index, false)?;
        let SocketAddr::V4(local) = socket.local_addr()? else {
            return Err(invalid("expected IPv4 bound address"));
        };
        Ok(Self {
            socket,
            local,
            index,
            identity,
            buffer: vec![0; RECEIVE_BUFFER_BYTES],
        })
    }

    pub fn local_addr(&self) -> SocketAddrV4 {
        self.local
    }

    /// One nonblocking send, with a fresh loopback identity check and an
    /// explicit outgoing interface and source address in IP_PKTINFO.
    /// No retries, broadcast or fallback to ordinary send_to.
    pub fn send_to(&self, index: u32, bytes: &[u8], destination: SocketAddrV4) -> io::Result<()> {
        if index != self.index
            || *destination.ip() != Ipv4Addr::LOCALHOST
            || destination.port() == 0
            || bytes.len() > MAX_DATAGRAM_BYTES
        {
            return Err(input("native UDP send outside loopback scope"));
        }
        if loopback_identity(index)? != self.identity {
            return Err(input("loopback interface identity changed"));
        }
        verify_device(&self.socket, index)?;
        send_packet(&self.socket, index, *self.local.ip(), bytes, destination, 0)
    }

    /// One nonblocking receive. None means no data; an invalid packet is
    /// consumed and rejected, never exposed as a partial datagram.
    pub fn try_receive(&mut self) -> io::Result<Option<ReceivedPacket>> {
        verify_device(&self.socket, self.index)?;
        let Some(packet) = receive_packet(&self.socket, &mut self.buffer, self.local.port())?
        else {
            return Ok(None);
        };
        check_loopback(packet.ingress, self.local, self.index)?;
        Ok(Some(packet))
    }
}

fn send_packet(
    socket: &UdpSocket,
    index: u32,
    source: Ipv4Addr,
    bytes: &[u8],
    destination: SocketAddrV4,
    flags: c_int,
) -> io::Result<()> {
    let mut name = SockAddrIn::from_v4(destination);
    let mut iov = IoVec {
        base: bytes.as_ptr().cast_mut().cast(),
        len: bytes.len(),
    };
    let mut control = Control {
        len: CONTROL_LEN,
        level: IPPROTO_IP,
        kind: IP_PKTINFO,
        index,
        spec_dst: source.octets(),
        ..Control::default()
    };
    let msg = message(&mut name, &mut iov, &mut control);
    // SAFETY: all pointers refer to live, initialized stack values or
    // the borrowed byte slice; sendmsg reads them for this call only.
    let sent = unsafe { sendmsg(socket.as_raw_fd(), &msg, flags) };
    if sent < 0 {
        return Err(io::Error::last_os_error());
    }
    if sent as usize != bytes.len() {
        return Err(io::Error::new(
            io::ErrorKind::WriteZero,
            "incomplete UDP send",
        ));
    }
    Ok(())
}

fn receive_packet(
    socket: &UdpSocket,
    buffer: &mut [u8],
    port: u16,
) -> io::Result<Option<ReceivedPacket>> {
    let mut name = SockAddrIn::default();
    let mut iov = IoVec {
        base: buffer.as_mut_ptr().cast(),
        len: buffer.len(),
    };
    let mut control = Control::default();
    let mut msg = message(&mut name, &mut iov, &mut control);
    // SAFETY: all buffers are live, aligned and initialized, with
    // capacities declared in msg/iov. recvmsg is nonblocking on this FD.
    let size = unsafe { recvmsg(socket.as_raw_fd(), &mut msg, 0) };
    if size < 0 {
        let error = io::Error::last_os_error();
        if error.kind() == io::ErrorKind::WouldBlock {
            return Ok(None);
        }
        return Err(error);
    }
    let ingress = decode_metadata(&msg, &name, &control, port)?;
    if size as usize > MAX_DATAGRAM_BYTES {
        return Err(invalid("UDP datagram exceeds protocol limit"));
    }
    let bytes = buffer
        .get(..size as usize)
        .ok_or_else(|| invalid("UDP datagram outside buffer"))?
        .to_vec();
    Ok(Some(ReceivedPacket { ingress, bytes }))
}

/// Explicit single-interface discovery transport. No automatic selection,
/// arbitrary UDP sends or exposed socket handle. Not yet used by the Daemon.
pub struct LinuxScopedUdp {
    socket: Option<UdpSocket>,
    selection: InterfaceSelection,
    authorization: NativeAuthorization,
    buffer: Vec<u8>,
}

impl LinuxScopedUdp {
    /// Authorize exactly one interface and bind its device before UDP/2425.
    /// A wildcard address on this device receives directed broadcasts; it
    /// does not mean an unbound wildcard socket. No port reuse.
    pub fn bind(selection: InterfaceSelection) -> io::Result<Self> {
        Self::bind_checked(selection, None)
    }

    pub(crate) fn bind_checked(
        selection: InterfaceSelection,
        review: Option<&[u8]>,
    ) -> io::Result<Self> {
        let mut authorization = NativeAuthorization::authorize(&[selection])?;
        if let Some(bytes) = review {
            authorization.check_review(bytes)?;
        }
        let subnet = Subnet::new(selection.address, selection.prefix)
            .map_err(|_| input("invalid discovery subnet"))?;
        let entry = DiscoveryAction {
            interface: selection,
            destination: SocketAddrV4::new(subnet.broadcast(), DISCOVERY_PORT),
            mode: DiscoveryMode::Entry,
        };
        authorization.preflight_action(entry)?;
        let socket = bind_device(
            SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, DISCOVERY_PORT),
            selection.index,
            true,
        )?;
        authorization.preflight_action(entry)?;
        Ok(Self {
            socket: Some(socket),
            selection,
            authorization,
            buffer: vec![0; RECEIVE_BUFFER_BYTES],
        })
    }

    pub(crate) fn scheduler_scope(&self) -> lanlink_core::discovery_policy::AuthorizedInterfaces {
        self.authorization.scheduler_scope()
    }

    pub fn is_revoked(&self) -> bool {
        self.authorization.is_revoked()
    }

    /// Sticky revocation immediately closes the socket.
    pub fn revoke(&mut self) {
        self.authorization.revoke();
        self.socket = None;
    }

    fn socket(&self) -> io::Result<&UdpSocket> {
        self.socket.as_ref().ok_or_else(|| {
            io::Error::new(io::ErrorKind::PermissionDenied, "discovery socket closed")
        })
    }

    fn check_device(&mut self) -> io::Result<()> {
        let result = self
            .socket()
            .and_then(|socket| verify_device(socket, self.selection.index));
        if result.is_err() {
            self.revoke();
        }
        result
    }

    /// One immediate discovery action. No retry, no ordinary send_to fallback.
    /// The direct-link flag and device binding constrain kernel routing, but
    /// they do not guarantee physical egress under arbitrary system changes.
    pub fn send(&mut self, action: DiscoveryAction, bytes: &[u8]) -> io::Result<()> {
        if action.interface != self.selection
            || DiscoveryEnvelope::parse(bytes)
                .and_then(|packet| packet.mode())
                .ok()
                != Some(action.mode)
        {
            return Err(input("invalid scoped discovery datagram or interface"));
        }
        self.check_device()?;
        if let Err(error) = self.authorization.preflight_action(action) {
            if self.authorization.is_revoked() {
                self.revoke();
            }
            return Err(error);
        }
        let result = send_packet(
            self.socket()?,
            self.selection.index,
            self.selection.address,
            bytes,
            action.destination,
            MSG_DONTROUTE,
        );
        if result.is_err() {
            self.revoke();
        }
        result
    }

    /// Read-only native text preflight, before the owner reserves a packet
    /// number or send attempt. Never cache success; send_text repeats it.
    pub fn preflight_text(
        &mut self,
        interface: InterfaceSelection,
        destination: SocketAddrV4,
    ) -> io::Result<()> {
        if interface != self.selection {
            return Err(input("invalid scoped text interface"));
        }
        self.check_device()?;
        let result = self.authorization.preflight_text(interface, destination);
        if self.authorization.is_revoked() {
            self.revoke();
        }
        result
    }

    /// One immediate strict SENDMSG or RECVMSG on the existing scoped socket.
    /// No discovery action impersonation, new socket, retry or fallback.
    /// Peer authorization/rate limits remain the session owner's responsibility.
    pub fn send_text(
        &mut self,
        interface: InterfaceSelection,
        destination: SocketAddrV4,
        bytes: &[u8],
    ) -> io::Result<()> {
        TextEnvelope::parse(bytes).map_err(|_| input("invalid scoped text datagram"))?;
        self.preflight_text(interface, destination)?;
        let result = send_packet(
            self.socket()?,
            self.selection.index,
            self.selection.address,
            bytes,
            destination,
            MSG_DONTROUTE,
        );
        if result.is_err() {
            self.revoke();
        }
        result
    }

    /// One nonblocking receive; invalid or out-of-scope packets are consumed
    /// without delivery. A native authorization/IO failure closes the socket.
    pub fn try_receive(&mut self) -> io::Result<Option<ReceivedPacket>> {
        self.check_device()?;
        if let Err(error) = self.authorization.refresh() {
            self.revoke();
            return Err(error);
        }
        let Some(socket) = self.socket.as_ref() else {
            return Err(input("discovery socket closed"));
        };
        let packet = match receive_packet(socket, &mut self.buffer, DISCOVERY_PORT) {
            Ok(Some(packet)) => packet,
            Ok(None) => return Ok(None),
            Err(error) if error.kind() == io::ErrorKind::InvalidData => return Err(error),
            Err(error) => {
                self.revoke();
                return Err(error);
            }
        };
        match self.authorization.check_ingress(packet.ingress) {
            Ok(Some(selection)) if selection == self.selection => {
                // Text and ACK can only arrive at the selected local unicast
                // destination. Preserve discovery's existing raw receive API;
                // malformed envelopes never qualify as text in the owner.
                if TextEnvelope::parse(&packet.bytes).is_ok()
                    && packet.ingress.destination
                        != SocketAddrV4::new(selection.address, DISCOVERY_PORT)
                {
                    return Ok(None);
                }
                Ok(Some(packet))
            }
            Ok(_) => Ok(None),
            Err(error) => {
                self.revoke();
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn localhost_selection() -> InterfaceSelection {
        snapshot()
            .unwrap()
            .into_iter()
            .find(|row| row.interface.selection.address == Ipv4Addr::LOCALHOST)
            .unwrap()
            .interface
            .selection
    }

    #[test]
    fn kernel_device_binding_and_direct_send_on_loopback_only() {
        let index = localhost_selection().index;
        let receiver =
            bind_device(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0), index, true).unwrap();
        let port = receiver.local_addr().unwrap().port();
        let sender = bind_device(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0), index, false).unwrap();
        verify_device(&receiver, index).unwrap();
        assert!(verify_device(&receiver, 0).is_err());
        assert!(bind_device(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0), 0, false).is_err());
        assert!(bind_device(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port), index, true).is_err());
        send_packet(
            &sender,
            index,
            Ipv4Addr::LOCALHOST,
            b"synthetic",
            SocketAddrV4::new(Ipv4Addr::LOCALHOST, port),
            MSG_DONTROUTE,
        )
        .unwrap();
        let start = std::time::Instant::now();
        let mut buffer = vec![0; RECEIVE_BUFFER_BYTES];
        let packet = loop {
            if let Some(packet) = receive_packet(&receiver, &mut buffer, port).unwrap() {
                break packet;
            }
            assert!(start.elapsed() < std::time::Duration::from_secs(2));
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(packet.bytes, b"synthetic");
        assert_eq!(packet.ingress.interface_index, index);
        assert_eq!(
            packet.ingress.source.port(),
            sender.local_addr().unwrap().port()
        );
        assert_eq!(
            packet.ingress.destination,
            SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)
        );
    }

    #[test]
    fn rejects_unapproved_loopback_and_revocation_closes_socket() {
        let selection = localhost_selection();
        assert!(LinuxScopedUdp::bind(selection).is_err());
        // Private test fixture: never make a synthetic production authorization.
        let socket = bind_device(
            SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0),
            selection.index,
            false,
        )
        .unwrap();
        let port = socket.local_addr().unwrap().port();
        let mut scoped = LinuxScopedUdp {
            socket: Some(socket),
            selection,
            authorization: NativeAuthorization::authorize(&[]).unwrap(),
            buffer: vec![0; RECEIVE_BUFFER_BYTES],
        };
        scoped.revoke();
        assert!(scoped.is_revoked());
        assert!(scoped.try_receive().is_err());
        assert!(
            bind_device(
                SocketAddrV4::new(Ipv4Addr::LOCALHOST, port),
                selection.index,
                false,
            )
            .is_ok()
        );
    }

    #[test]
    fn rejects_missing_truncated_and_wrong_metadata() {
        let local = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 20000);
        let mut name = SockAddrIn::from_v4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 20001));
        let mut iov = IoVec {
            base: std::ptr::null_mut(),
            len: 0,
        };
        let mut control = Control {
            len: CONTROL_LEN,
            level: IPPROTO_IP,
            kind: IP_PKTINFO,
            index: 7,
            spec_dst: [192, 0, 2, 5],
            addr: Ipv4Addr::LOCALHOST.octets(),
            ..Control::default()
        };
        let mut msg = message(&mut name, &mut iov, &mut control);
        let ingress = decode_ingress(&msg, &name, &control, local, 7).unwrap();
        assert_eq!(ingress.destination, local);
        assert_eq!(ingress.interface_index, 7);
        // Absence, short/long control, flags, bad type/length and wrong scope.
        for length in [0, CONTROL_LEN - 1, CONTROL_SPACE + 1] {
            msg.control_len = length;
            assert!(decode_ingress(&msg, &name, &control, local, 7).is_err());
        }
        msg.control_len = CONTROL_SPACE;
        for flags in [MSG_TRUNC, MSG_CTRUNC] {
            msg.flags = flags;
            assert!(decode_ingress(&msg, &name, &control, local, 7).is_err());
        }
        msg.flags = 0;
        control.len -= 1;
        assert!(decode_ingress(&msg, &name, &control, local, 7).is_err());
        control.len = CONTROL_LEN;
        control.kind = 0;
        assert!(decode_ingress(&msg, &name, &control, local, 7).is_err());
        control.kind = IP_PKTINFO;
        assert!(decode_ingress(&msg, &name, &control, local, 8).is_err());
        control.index = 0;
        assert!(decode_ingress(&msg, &name, &control, local, 0).is_err());
        control.index = 7;
        control.addr = [192, 0, 2, 5];
        assert!(decode_ingress(&msg, &name, &control, local, 7).is_err());
        control.addr = Ipv4Addr::LOCALHOST.octets();
        name.port = 0;
        assert!(decode_ingress(&msg, &name, &control, local, 7).is_err());
    }
}
