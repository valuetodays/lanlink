//! Windows x86-64 Winsock IPv4 IP_PKTINFO transport. This increment is
//! deliberately restricted to 127.0.0.1; no broadcast or LAN authority.
use crate::{invalid, snapshot};
use lanlink_core::discovery_policy::Ingress;
use lanlink_core::ipmsg_discovery::MAX_DATAGRAM_BYTES;
use std::ffi::{c_int, c_void};
use std::io;
use std::mem::{offset_of, size_of};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::os::windows::io::AsRawSocket;

const AF_INET: u16 = 2;
const IPPROTO_IP: c_int = 0;
const IP_PKTINFO: c_int = 19;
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

#[link(name = "ws2_32")]
unsafe extern "system" {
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

fn decode_ingress(
    msg: &MsgHdr,
    name: &SockAddrIn,
    control: &Control,
    local: SocketAddrV4,
    index: u32,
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
    let destination = SocketAddrV4::new(Ipv4Addr::from(control.addr), local.port());
    if control.index != index
        || destination != local
        || *source.ip() != Ipv4Addr::LOCALHOST
        || source.port() == 0
    {
        return Err(invalid("UDP packet outside loopback scope"));
    }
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
            addr: self.local.ip().octets(),
        };
        let mut msg = message(&mut name, &mut iov, &mut control);
        let mut sent = 0;
        // SAFETY: live initialized buffers; synchronous WSASendMsg does
        // not retain them. Payload is read-only for this call.
        let status = unsafe {
            (self.send_msg)(
                self.socket.as_raw_socket() as usize,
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

    /// One nonblocking receive. None means no data; an invalid packet is
    /// consumed and rejected, never exposed as a partial datagram.
    pub fn try_receive(&mut self) -> io::Result<Option<ReceivedPacket>> {
        let mut name = SockAddrIn::default();
        let mut iov = WsaBuf {
            base: self.buffer.as_mut_ptr().cast(),
            len: self.buffer.len() as u32,
        };
        let mut control = Control::default();
        let mut msg = message(&mut name, &mut iov, &mut control);
        let mut size = 0;
        // SAFETY: live, aligned, initialized buffers with declared capacity;
        // synchronous WSARecvMsg on a nonblocking socket.
        let status = unsafe {
            (self.recv_msg)(
                self.socket.as_raw_socket() as usize,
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
        let ingress = decode_ingress(&msg, &name, &control, self.local, self.index)?;
        if size as usize > MAX_DATAGRAM_BYTES {
            return Err(invalid("UDP datagram exceeds protocol limit"));
        }
        let bytes = self
            .buffer
            .get(..size as usize)
            .ok_or_else(|| invalid("UDP datagram outside buffer"))?
            .to_vec();
        Ok(Some(ReceivedPacket { ingress, bytes }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
