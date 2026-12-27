//! Windows x86-64 Winsock IPv4 IP_PKTINFO transport.
//! Explicit scoped discovery adapter; not wired into Daemon.
use crate::authorization::NativeAuthorization;
use crate::{invalid, snapshot};
use lanlink_core::discovery_policy::{
    DISCOVERY_PORT, DiscoveryAction, Ingress, InterfaceSelection, Subnet,
};
use lanlink_core::ipmsg_discovery::{DiscoveryEnvelope, DiscoveryMode, MAX_DATAGRAM_BYTES};
use lanlink_core::ipmsg_text::TextEnvelope;
use std::ffi::{c_int, c_void};
use std::io;
use std::mem::{offset_of, size_of};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::os::windows::io::{AsRawSocket, FromRawSocket};

const AF_INET: u16 = 2;
const IPPROTO_IP: c_int = 0;
const IP_PKTINFO: c_int = 19;
const IP_IFLIST: c_int = 28;
const IP_ADD_IFLIST: c_int = 29;
const IP_UNICAST_IF: c_int = 31;
const IP_GET_IFLIST: c_int = 33;
const IP_TTL: c_int = 4;
const SOL_SOCKET: c_int = 0xffff;
const SO_EXCLUSIVEADDRUSE: c_int = -5;
const SOCK_DGRAM: c_int = 2;
const IPPROTO_UDP: c_int = 17;
const WSA_FLAG_NO_HANDLE_INHERIT: u32 = 0x80;
const MSG_CTRUNC: u32 = 0x0200;
const MSG_TRUNC: u32 = 0x0100;
const RECEIVE_BUFFER_BYTES: usize = 65_535;
const CONTROL_LEN: usize = 24; // WSA_CMSG_LEN(sizeof(IN_PKTINFO))
const CONTROL_SPACE: usize = 24; // WSA_CMSG_SPACE(sizeof(IN_PKTINFO))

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
struct WsaBuf {
    len: u32,
    base: *mut c_void,
}

#[repr(C)]
struct MsgHdr {
    name: *mut c_void,
    name_len: c_int,
    iov: *mut WsaBuf,
    iov_len: u32,
    control: WsaBuf,
    flags: u32,
}

// Exactly one aligned WSACMSGHDR followed by IN_PKTINFO.
#[repr(C)]
#[derive(Default)]
struct Control {
    len: usize,
    level: c_int,
    kind: c_int,
    addr: [u8; 4],
    index: u32,
}

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

const RECV_MSG_ID: Guid = Guid {
    data1: 0xf689d7c8,
    data2: 0x6f1f,
    data3: 0x436b,
    data4: [0x8a, 0x53, 0xe5, 0x4f, 0xe3, 0x51, 0xc3, 0x22],
};
const SEND_MSG_ID: Guid = Guid {
    data1: 0xa441e712,
    data2: 0x754f,
    data3: 0x43ca,
    data4: [0x84, 0xa7, 0x0d, 0xee, 0x44, 0xcf, 0x60, 0x6d],
};
const SIO_GET_EXTENSION_FUNCTION_POINTER: u32 = 0xc8000006;
const WSAEMSGSIZE: i32 = 10040;

type RecvMsg =
    unsafe extern "system" fn(usize, *mut MsgHdr, *mut u32, *mut c_void, *mut c_void) -> c_int;
type SendMsg =
    unsafe extern "system" fn(usize, *mut MsgHdr, u32, *mut u32, *mut c_void, *mut c_void) -> c_int;

const _: () = {
    assert!(size_of::<SockAddrIn>() == 16);
    assert!(size_of::<WsaBuf>() == 16);
    assert!(offset_of!(WsaBuf, base) == 8);
    assert!(size_of::<MsgHdr>() == 56);
    assert!(offset_of!(MsgHdr, control) == 32);
    assert!(offset_of!(MsgHdr, flags) == 48);
    assert!(size_of::<Control>() == CONTROL_SPACE);
    assert!(offset_of!(Control, addr) == 16);
    assert!(offset_of!(Control, index) == 20);
    assert!(size_of::<Guid>() == 16);
};

// WSADATA layout on x64 MSVC. The returned vendor pointer is not dereferenced.
#[repr(C)]
struct WsaData {
    version: u16,
    high_version: u16,
    max_sockets: u16,
    max_udp: u16,
    vendor: *mut c_void,
    description: [u8; 257],
    system_status: [u8; 129],
}

const _: () = {
    assert!(size_of::<WsaData>() == 408);
    assert!(offset_of!(WsaData, vendor) == 8);
    assert!(offset_of!(WsaData, description) == 16);
};

#[link(name = "ws2_32")]
unsafe extern "system" {
    fn WSAStartup(version: u16, data: *mut WsaData) -> c_int;
    fn WSACleanup() -> c_int;
    fn WSASocketW(
        family: c_int,
        kind: c_int,
        protocol: c_int,
        info: *mut c_void,
        group: u32,
        flags: u32,
    ) -> usize;
    fn bind(socket: usize, address: *const c_void, len: c_int) -> c_int;
    fn getsockopt(
        socket: usize,
        level: c_int,
        name: c_int,
        value: *mut c_void,
        len: *mut c_int,
    ) -> c_int;
    fn setsockopt(
        socket: usize,
        level: c_int,
        name: c_int,
        value: *const c_void,
        len: c_int,
    ) -> c_int;
    fn WSAIoctl(
        socket: usize,
        code: u32,
        input: *mut c_void,
        input_len: u32,
        output: *mut c_void,
        output_len: u32,
        returned: *mut u32,
        overlapped: *mut c_void,
        completion: *mut c_void,
    ) -> c_int;
    fn WSAGetLastError() -> c_int;
}

fn last_error() -> io::Error {
    // SAFETY: reads the calling thread's Winsock error after a failed call.
    io::Error::from_raw_os_error(unsafe { WSAGetLastError() })
}

fn query_extension(socket: &UdpSocket, mut id: Guid) -> io::Result<*mut c_void> {
    let mut function: *mut c_void = std::ptr::null_mut();
    let mut returned = 0;
    // SAFETY: live Winsock socket, initialized GUID and pointer-sized output;
    // no overlapped operation or completion callback is requested.
    let status = unsafe {
        WSAIoctl(
            socket.as_raw_socket() as usize,
            SIO_GET_EXTENSION_FUNCTION_POINTER,
            (&mut id as *mut Guid).cast(),
            size_of::<Guid>() as u32,
            (&mut function as *mut *mut c_void).cast(),
            size_of::<*mut c_void>() as u32,
            &mut returned,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if status != 0 {
        return Err(last_error());
    }
    if returned as usize != size_of::<*mut c_void>() || function.is_null() {
        return Err(invalid("invalid Winsock extension pointer"));
    }
    Ok(function)
}

fn input(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn loopback_identity(index: u32) -> io::Result<Vec<u8>> {
    if index == 0 {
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

fn message(name: &mut SockAddrIn, iov: &mut WsaBuf, control: &mut Control) -> MsgHdr {
    MsgHdr {
        name: (name as *mut SockAddrIn).cast(),
        name_len: size_of::<SockAddrIn>() as c_int,
        iov,
        iov_len: 1,
        control: WsaBuf {
            len: CONTROL_SPACE as u32,
            base: (control as *mut Control).cast(),
        },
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
    if msg.control.len as usize != CONTROL_LEN
        || control.len != CONTROL_LEN
        || control.level != IPPROTO_IP
        || control.kind != IP_PKTINFO
        || control.index == 0
    {
        return Err(invalid("invalid IPv4 packet metadata"));
    }
    let source = SocketAddrV4::new(Ipv4Addr::from(name.address), u16::from_be(name.port));
    // On receive, IN_PKTINFO.ipi_addr is the packet destination.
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
pub struct WindowsLoopbackUdp {
    socket: UdpSocket,
    local: SocketAddrV4,
    index: u32,
    identity: Vec<u8>,
    buffer: Vec<u8>,
    recv_msg: RecvMsg,
    send_msg: SendMsg,
}

impl WindowsLoopbackUdp {
    /// Binds only 127.0.0.1; port zero requests an ephemeral OS port.
    pub fn bind(address: SocketAddrV4, index: u32) -> io::Result<Self> {
        if *address.ip() != Ipv4Addr::LOCALHOST {
            return Err(input("native UDP bind requires localhost"));
        }
        let identity = loopback_identity(index)?;
        let socket = UdpSocket::bind(address)?;
        socket.set_broadcast(false)?;
        let enabled: c_int = 1;
        // SAFETY: live IPv4 datagram socket and correctly sized initialized
        // integer; synchronous setsockopt does not retain the pointer.
        let status = unsafe {
            setsockopt(
                socket.as_raw_socket() as usize,
                IPPROTO_IP,
                IP_PKTINFO,
                (&enabled as *const c_int).cast(),
                size_of::<c_int>() as c_int,
            )
        };
        if status != 0 {
            return Err(last_error());
        }
        // SAFETY: Winsock returned non-null function pointers for the SDK
        // GUIDs and signatures above, tied to this live socket provider.
        let recv_msg = unsafe {
            std::mem::transmute::<*mut c_void, RecvMsg>(query_extension(&socket, RECV_MSG_ID)?)
        };
        let send_msg = unsafe {
            std::mem::transmute::<*mut c_void, SendMsg>(query_extension(&socket, SEND_MSG_ID)?)
        };
        socket.set_nonblocking(true)?;
        let SocketAddr::V4(local) = socket.local_addr()? else {
            return Err(invalid("expected IPv4 bound address"));
        };
        Ok(Self {
            socket,
            local,
            index,
            identity,
            buffer: vec![0; RECEIVE_BUFFER_BYTES],
            recv_msg,
            send_msg,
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
        send_packet(
            &self.socket,
            self.send_msg,
            index,
            *self.local.ip(),
            bytes,
            destination,
        )
    }

    /// One nonblocking receive. None means no data; an invalid packet is
    /// consumed and rejected, never exposed as a partial datagram.
    pub fn try_receive(&mut self) -> io::Result<Option<ReceivedPacket>> {
        let Some(packet) = receive_packet(
            &self.socket,
            self.recv_msg,
            &mut self.buffer,
            self.local.port(),
        )?
        else {
            return Ok(None);
        };
        check_loopback(packet.ingress, self.local, self.index)?;
        Ok(Some(packet))
    }
}

fn send_packet(
    socket: &UdpSocket,
    send_msg: SendMsg,
    index: u32,
    source: Ipv4Addr,
    bytes: &[u8],
    destination: SocketAddrV4,
) -> io::Result<()> {
    let mut name = SockAddrIn::from_v4(destination);
    let mut iov = WsaBuf {
        base: bytes.as_ptr().cast_mut().cast(),
        len: bytes.len() as u32,
    };
    let mut control = Control {
        len: CONTROL_LEN,
        level: IPPROTO_IP,
        kind: IP_PKTINFO,
        index,
        addr: source.octets(),
    };
    let mut msg = message(&mut name, &mut iov, &mut control);
    let mut sent = 0;
    // SAFETY: live initialized buffers; synchronous WSASendMsg does
    // not retain them. Payload is read-only for this call.
    let status = unsafe {
        (send_msg)(
            socket.as_raw_socket() as usize,
            &mut msg,
            0,
            &mut sent,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if status != 0 {
        return Err(last_error());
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
    recv_msg: RecvMsg,
    buffer: &mut [u8],
    port: u16,
) -> io::Result<Option<ReceivedPacket>> {
    let mut name = SockAddrIn::default();
    let mut iov = WsaBuf {
        base: buffer.as_mut_ptr().cast(),
        len: buffer.len() as u32,
    };
    let mut control = Control::default();
    let mut msg = message(&mut name, &mut iov, &mut control);
    let mut size = 0;
    // SAFETY: live, aligned, initialized buffers with declared capacity;
    // synchronous WSARecvMsg on a nonblocking socket.
    let status = unsafe {
        (recv_msg)(
            socket.as_raw_socket() as usize,
            &mut msg,
            &mut size,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if status != 0 {
        let error = last_error();
        if error.kind() == io::ErrorKind::WouldBlock {
            return Ok(None);
        }
        if error.raw_os_error() == Some(WSAEMSGSIZE) {
            return Err(invalid("truncated UDP data or control"));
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

// Keep a separate Winsock reference until after the owned socket is closed.
struct Winsock;

impl Winsock {
    fn start() -> io::Result<Self> {
        let mut data = std::mem::MaybeUninit::<WsaData>::zeroed();
        // SAFETY: writable x64 WSADATA; WSAStartup returns its error directly.
        let status = unsafe { WSAStartup(0x0202, data.as_mut_ptr()) };
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status));
        }
        let guard = Self;
        // SAFETY: successful startup initializes the WSADATA version.
        if unsafe { (*data.as_ptr()).version } != 0x0202 {
            return Err(invalid("Winsock 2.2 unavailable"));
        }
        Ok(guard)
    }
}

impl Drop for Winsock {
    fn drop(&mut self) {
        // SAFETY: balances exactly one successful WSAStartup.
        unsafe { WSACleanup() };
    }
}

fn set_dword(socket: &UdpSocket, level: c_int, name: c_int, value: u32) -> io::Result<()> {
    // SAFETY: live socket and initialized four-byte option value.
    if unsafe {
        setsockopt(
            socket.as_raw_socket() as usize,
            level,
            name,
            (&value as *const u32).cast(),
            size_of::<u32>() as c_int,
        )
    } != 0
    {
        return Err(last_error());
    }
    Ok(())
}

fn get_dword(socket: &UdpSocket, level: c_int, name: c_int) -> io::Result<u32> {
    let mut value = 0u32;
    let mut len = size_of::<u32>() as c_int;
    // SAFETY: live socket, writable four-byte buffer and length.
    if unsafe {
        getsockopt(
            socket.as_raw_socket() as usize,
            level,
            name,
            (&mut value as *mut u32).cast(),
            &mut len,
        )
    } != 0
    {
        return Err(last_error());
    }
    if len as usize != size_of::<u32>() {
        return Err(invalid("unexpected Winsock option length"));
    }
    Ok(value)
}

fn verify_scope(socket: &UdpSocket, index: u32) -> io::Result<()> {
    if index == 0
        || get_dword(socket, IPPROTO_IP, IP_IFLIST)? == 0
        || get_dword(socket, IPPROTO_IP, IP_GET_IFLIST)? != index
        || get_dword(socket, IPPROTO_IP, IP_UNICAST_IF)? != index
        || get_dword(socket, IPPROTO_IP, IP_PKTINFO)? == 0
        || get_dword(socket, IPPROTO_IP, IP_TTL)? != 1
        || get_dword(socket, SOL_SOCKET, SO_EXCLUSIVEADDRUSE)? == 0
    {
        return Err(invalid("Winsock interface restriction mismatch"));
    }
    Ok(())
}

struct ScopedSocket {
    socket: UdpSocket,
    _winsock: Winsock,
    recv_msg: RecvMsg,
    send_msg: SendMsg,
}

fn bind_scoped(address: SocketAddrV4, index: u32, broadcast: bool) -> io::Result<ScopedSocket> {
    if !(1..=0x00ff_ffff).contains(&index) {
        return Err(input("invalid IPv4 interface index"));
    }
    let winsock = Winsock::start()?;
    // SAFETY: valid Winsock IPv4 UDP parameters, no provider-info pointer.
    let handle = unsafe {
        WSASocketW(
            c_int::from(AF_INET),
            SOCK_DGRAM,
            IPPROTO_UDP,
            std::ptr::null_mut(),
            0,
            WSA_FLAG_NO_HANDLE_INHERIT,
        )
    };
    if handle == usize::MAX {
        return Err(last_error());
    }
    // SAFETY: newly created socket has exactly one owner.
    let socket = unsafe { UdpSocket::from_raw_socket(handle as _) };
    set_dword(&socket, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, 1)?;
    set_dword(&socket, IPPROTO_IP, IP_IFLIST, 1)?;
    set_dword(&socket, IPPROTO_IP, IP_ADD_IFLIST, index)?;
    // IP_UNICAST_IF sets the network-order index; getsockopt returns host order.
    set_dword(&socket, IPPROTO_IP, IP_UNICAST_IF, index.to_be())?;
    set_dword(&socket, IPPROTO_IP, IP_TTL, 1)?;
    set_dword(&socket, IPPROTO_IP, IP_PKTINFO, 1)?;
    socket.set_broadcast(broadcast)?;
    socket.set_nonblocking(true)?;
    verify_scope(&socket, index)?;
    let native = SockAddrIn::from_v4(address);
    // SAFETY: initialized sockaddr_in and exact native ABI size.
    if unsafe {
        bind(
            handle,
            (&native as *const SockAddrIn).cast(),
            size_of::<SockAddrIn>() as c_int,
        )
    } != 0
    {
        return Err(last_error());
    }
    verify_scope(&socket, index)?;
    // SAFETY: SDK extension pointers matched to this socket provider.
    let recv_msg = unsafe {
        std::mem::transmute::<*mut c_void, RecvMsg>(query_extension(&socket, RECV_MSG_ID)?)
    };
    let send_msg = unsafe {
        std::mem::transmute::<*mut c_void, SendMsg>(query_extension(&socket, SEND_MSG_ID)?)
    };
    Ok(ScopedSocket {
        socket,
        _winsock: winsock,
        recv_msg,
        send_msg,
    })
}

/// Single-interface candidate. No automatically selected interface or raw
/// socket exposure; not yet wired into production CLI/Daemon.
pub struct WindowsScopedUdp {
    socket: Option<ScopedSocket>,
    selection: InterfaceSelection,
    authorization: NativeAuthorization,
    buffer: Vec<u8>,
}

impl WindowsScopedUdp {
    /// An exclusive wildcard bind is required to receive directed broadcast.
    /// Only one such socket per port; multi-interface orchestration is later.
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
        let socket = bind_scoped(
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

    pub fn revoke(&mut self) {
        self.authorization.revoke();
        self.socket = None;
    }

    fn socket(&self) -> io::Result<&ScopedSocket> {
        self.socket.as_ref().ok_or_else(|| {
            io::Error::new(io::ErrorKind::PermissionDenied, "discovery socket closed")
        })
    }

    fn check_scope(&mut self) -> io::Result<()> {
        let result = self
            .socket()
            .and_then(|socket| verify_scope(&socket.socket, self.selection.index));
        if result.is_err() {
            self.revoke();
        }
        result
    }

    /// One immediate discovery datagram, without fallback or retry.
    /// Kernel options and route preflight do not prove physical isolation.
    pub fn send(&mut self, action: DiscoveryAction, bytes: &[u8]) -> io::Result<()> {
        if action.interface != self.selection
            || DiscoveryEnvelope::parse(bytes)
                .and_then(|packet| packet.mode())
                .ok()
                != Some(action.mode)
        {
            return Err(input("invalid scoped discovery datagram or interface"));
        }
        self.check_scope()?;
        if let Err(error) = self.authorization.preflight_action(action) {
            if self.authorization.is_revoked() {
                self.revoke();
            }
            return Err(error);
        }
        let socket = self.socket()?;
        let result = send_packet(
            &socket.socket,
            socket.send_msg,
            self.selection.index,
            self.selection.address,
            bytes,
            action.destination,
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
        self.check_scope()?;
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
        let socket = self.socket()?;
        let result = send_packet(
            &socket.socket,
            socket.send_msg,
            self.selection.index,
            self.selection.address,
            bytes,
            destination,
        );
        if result.is_err() {
            self.revoke();
        }
        result
    }

    pub fn try_receive(&mut self) -> io::Result<Option<ReceivedPacket>> {
        self.check_scope()?;
        if let Err(error) = self.authorization.refresh() {
            self.revoke();
            return Err(error);
        }
        let Some(socket) = self.socket.as_ref() else {
            return Err(input("discovery socket closed"));
        };
        let packet = match receive_packet(
            &socket.socket,
            socket.recv_msg,
            &mut self.buffer,
            DISCOVERY_PORT,
        ) {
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
                if !text_destination_allowed(&packet, selection) {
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

// Preserve discovery's raw receive API. Only parsed text/ACK gets the
// extra destination check; the owner still authenticates no peer here.
fn text_destination_allowed(packet: &ReceivedPacket, selection: InterfaceSelection) -> bool {
    TextEnvelope::parse(&packet.bytes).is_err()
        || packet.ingress.destination == SocketAddrV4::new(selection.address, DISCOVERY_PORT)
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
    fn scoped_socket_options_and_packet_metadata_on_loopback_only() {
        let index = localhost_selection().index;
        let receiver =
            bind_scoped(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0), index, true).unwrap();
        let port = receiver.socket.local_addr().unwrap().port();
        let sender = bind_scoped(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0), index, false).unwrap();
        verify_scope(&receiver.socket, index).unwrap();
        assert!(verify_scope(&receiver.socket, 0).is_err());
        assert!(bind_scoped(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port), index, true).is_err());
        send_packet(
            &sender.socket,
            sender.send_msg,
            index,
            Ipv4Addr::LOCALHOST,
            b"synthetic",
            SocketAddrV4::new(Ipv4Addr::LOCALHOST, port),
        )
        .unwrap();
        let start = std::time::Instant::now();
        let mut buffer = vec![0; RECEIVE_BUFFER_BYTES];
        let packet = loop {
            if let Some(packet) =
                receive_packet(&receiver.socket, receiver.recv_msg, &mut buffer, port).unwrap()
            {
                break packet;
            }
            assert!(start.elapsed() < std::time::Duration::from_secs(2));
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(packet.bytes, b"synthetic");
        assert_eq!(packet.ingress.interface_index, index);
        assert_eq!(
            packet.ingress.source.port(),
            sender.socket.local_addr().unwrap().port()
        );
        assert_eq!(
            packet.ingress.destination,
            SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)
        );
    }

    #[test]
    fn native_text_and_ack_loopback_metadata_and_oversize() {
        let index = localhost_selection().index;
        let a = bind_scoped(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0), index, false).unwrap();
        let b = bind_scoped(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0), index, false).unwrap();
        let a_port = a.socket.local_addr().unwrap().port();
        let b_port = b.socket.local_addr().unwrap().port();
        let mut buffer = vec![0; RECEIVE_BUFFER_BYTES];
        for (sender, receiver, from_port, to_port, bytes) in [
            (
                &a,
                &b,
                a_port,
                b_port,
                b"1:101:fixture:host:288:synthetic\0".as_slice(),
            ),
            (
                &b,
                &a,
                b_port,
                a_port,
                b"1:102:fixture:host:33:101\0".as_slice(),
            ),
        ] {
            let expected = TextEnvelope::parse(bytes).unwrap();
            let destination = SocketAddrV4::new(Ipv4Addr::LOCALHOST, to_port);
            verify_scope(&sender.socket, index).unwrap();
            verify_scope(&receiver.socket, index).unwrap();
            send_packet(
                &sender.socket,
                sender.send_msg,
                index,
                Ipv4Addr::LOCALHOST,
                bytes,
                destination,
            )
            .unwrap();
            let start = std::time::Instant::now();
            loop {
                if let Some(packet) =
                    receive_packet(&receiver.socket, receiver.recv_msg, &mut buffer, to_port)
                        .unwrap()
                {
                    assert_eq!(packet.bytes, bytes);
                    assert_eq!(TextEnvelope::parse(&packet.bytes).unwrap(), expected);
                    assert_eq!(packet.ingress.interface_index, index);
                    assert_eq!(packet.ingress.destination, destination);
                    assert_eq!(
                        packet.ingress.source,
                        SocketAddrV4::new(Ipv4Addr::LOCALHOST, from_port)
                    );
                    break;
                }
                assert!(start.elapsed() < std::time::Duration::from_secs(2));
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }

        // Inject an oversized datagram only through the private loopback fixture.
        let bytes = vec![0; MAX_DATAGRAM_BYTES + 1];
        send_packet(
            &a.socket,
            a.send_msg,
            index,
            Ipv4Addr::LOCALHOST,
            &bytes,
            SocketAddrV4::new(Ipv4Addr::LOCALHOST, b_port),
        )
        .unwrap();
        let start = std::time::Instant::now();
        loop {
            match receive_packet(&b.socket, b.recv_msg, &mut buffer, b_port) {
                Ok(None) => {}
                Err(error) if error.kind() == io::ErrorKind::InvalidData => break,
                _ => panic!("oversized text fixture was not rejected"),
            }
            assert!(start.elapsed() < std::time::Duration::from_secs(2));
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn text_destination_filter_preserves_discovery_but_rejects_broadcast_text() {
        let selection = InterfaceSelection {
            index: 7,
            address: Ipv4Addr::new(192, 0, 2, 1),
            prefix: 24,
        };
        let mut packet = ReceivedPacket {
            ingress: Ingress {
                interface_index: selection.index,
                source: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 2), DISCOVERY_PORT),
                destination: SocketAddrV4::new(selection.address, DISCOVERY_PORT),
            },
            bytes: b"1:101:fixture:host:288:synthetic\0".to_vec(),
        };
        for bytes in [
            b"1:101:fixture:host:288:synthetic\0".as_slice(),
            b"1:102:fixture:host:33:101\0".as_slice(),
        ] {
            packet.bytes = bytes.to_vec();
            packet.ingress.destination = SocketAddrV4::new(selection.address, DISCOVERY_PORT);
            assert!(text_destination_allowed(&packet, selection));
            packet
                .ingress
                .destination
                .set_ip(Ipv4Addr::new(192, 0, 2, 255));
            assert!(!text_destination_allowed(&packet, selection));
            packet.ingress.destination.set_ip(Ipv4Addr::BROADCAST);
            assert!(!text_destination_allowed(&packet, selection));
        }
        packet.bytes = b"1:1:fixture:host:1:x".to_vec();
        assert!(text_destination_allowed(&packet, selection));
    }

    #[test]
    fn scoped_text_rejects_invalid_payload_interface_and_ungranted_scope() {
        let selection = localhost_selection();
        let socket = bind_scoped(
            SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0),
            selection.index,
            false,
        )
        .unwrap();
        let receiver = bind_scoped(
            SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0),
            selection.index,
            false,
        )
        .unwrap();
        let port = receiver.socket.local_addr().unwrap().port();
        let destination = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        let mut scoped = WindowsScopedUdp {
            socket: Some(socket),
            selection,
            authorization: NativeAuthorization::authorize(&[]).unwrap(),
            buffer: vec![0; RECEIVE_BUFFER_BYTES],
        };
        let message = b"1:101:fixture:host:288:synthetic\0";
        let mut other = selection;
        other.index = 0;
        assert_eq!(
            scoped
                .send_text(other, destination, message)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            scoped
                .send_text(selection, destination, b"1:1:fixture:host:1:x")
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        assert!(scoped.send_text(selection, destination, message).is_err());
        scoped.revoke();
        assert!(scoped.send_text(selection, destination, message).is_err());
        let mut buffer = vec![0; RECEIVE_BUFFER_BYTES];
        assert!(
            receive_packet(&receiver.socket, receiver.recv_msg, &mut buffer, port)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn scoped_revocation_closes_socket() {
        let selection = localhost_selection();
        assert!(WindowsScopedUdp::bind(selection).is_err());
        let socket = bind_scoped(
            SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0),
            selection.index,
            false,
        )
        .unwrap();
        let port = socket.socket.local_addr().unwrap().port();
        let mut scoped = WindowsScopedUdp {
            socket: Some(socket),
            selection,
            authorization: NativeAuthorization::authorize(&[]).unwrap(),
            buffer: vec![0; RECEIVE_BUFFER_BYTES],
        };
        scoped.revoke();
        assert!(scoped.is_revoked());
        assert!(scoped.try_receive().is_err());
        assert!(
            bind_scoped(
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
        let mut iov = WsaBuf {
            base: std::ptr::null_mut(),
            len: 0,
        };
        let mut control = Control {
            len: CONTROL_LEN,
            level: IPPROTO_IP,
            kind: IP_PKTINFO,
            index: 7,
            addr: Ipv4Addr::LOCALHOST.octets(),
        };
        let mut msg = message(&mut name, &mut iov, &mut control);
        let ingress = decode_ingress(&msg, &name, &control, local, 7).unwrap();
        assert_eq!(ingress.destination, local);
        assert_eq!(ingress.interface_index, 7);
        // Absence, short/long control, flags, bad type/length and wrong scope.
        for length in [0, CONTROL_LEN - 1, CONTROL_SPACE + 1] {
            msg.control.len = length as u32;
            assert!(decode_ingress(&msg, &name, &control, local, 7).is_err());
        }
        msg.control.len = CONTROL_SPACE as u32;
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
