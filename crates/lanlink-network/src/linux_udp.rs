//! Linux x86-64 glibc IPv4 IP_PKTINFO transport. This increment is
//! deliberately restricted to 127.0.0.1; no broadcast or LAN authority.
use crate::{invalid, snapshot};
use lanlink_core::discovery_policy::Ingress;
use lanlink_core::ipmsg_discovery::MAX_DATAGRAM_BYTES;
use std::ffi::{c_int, c_uint, c_void};
use std::io;
use std::mem::{offset_of, size_of};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::os::fd::AsRawFd;

const AF_INET: u16 = 2;
const IPPROTO_IP: c_int = 0;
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
    fn setsockopt(
        fd: c_int,
        level: c_int,
        name: c_int,
        value: *const c_void,
        len: c_uint,
    ) -> c_int;
    fn recvmsg(fd: c_int, message: *mut MsgHdr, flags: c_int) -> isize;
    fn sendmsg(fd: c_int, message: *const MsgHdr, flags: c_int) -> isize;
}

fn input(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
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

fn message(
    name: &mut SockAddrIn,
    iov: &mut IoVec,
    control: &mut Control,
) -> MsgHdr {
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
        let socket = UdpSocket::bind(address)?;
        socket.set_broadcast(false)?;
        socket.set_nonblocking(true)?;
        let enabled: c_int = 1;
        // SAFETY: live IPv4 datagram FD and correctly sized initialized
        // integer; synchronous setsockopt does not retain the pointer.
        let status = unsafe {
            setsockopt(
                socket.as_raw_fd(),
                IPPROTO_IP,
                IP_PKTINFO,
                (&enabled as *const c_int).cast(),
                size_of::<c_int>() as c_uint,
            )
        };
        if status != 0 {
            return Err(io::Error::last_os_error());
        }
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
    pub fn send_to(
        &self,
        index: u32,
        bytes: &[u8],
        destination: SocketAddrV4,
    ) -> io::Result<()> {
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
        let mut iov = IoVec {
            base: bytes.as_ptr().cast_mut().cast(),
            len: bytes.len(),
        };
        let mut control = Control {
            len: CONTROL_LEN,
            level: IPPROTO_IP,
            kind: IP_PKTINFO,
            index,
            spec_dst: self.local.ip().octets(),
            ..Control::default()
        };
        let msg = message(&mut name, &mut iov, &mut control);
        // SAFETY: all pointers refer to live, initialized stack values or
        // the borrowed byte slice; sendmsg reads them for this call only.
        let sent = unsafe { sendmsg(self.socket.as_raw_fd(), &msg, 0) };
        if sent < 0 {
            return Err(io::Error::last_os_error());
        }
        if sent as usize != bytes.len() {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "incomplete UDP send"));
        }
        Ok(())
    }

    /// One nonblocking receive. None means no data; an invalid packet is
    /// consumed and rejected, never exposed as a partial datagram.
    pub fn try_receive(&mut self) -> io::Result<Option<ReceivedPacket>> {
        let mut name = SockAddrIn::default();
        let mut iov = IoVec {
            base: self.buffer.as_mut_ptr().cast(),
            len: self.buffer.len(),
        };
        let mut control = Control::default();
        let mut msg = message(&mut name, &mut iov, &mut control);
        // SAFETY: all buffers are live, aligned and initialized, with
        // capacities declared in msg/iov. recvmsg is nonblocking on this FD.
        let size = unsafe { recvmsg(self.socket.as_raw_fd(), &mut msg, 0) };
        if size < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::WouldBlock {
                return Ok(None);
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
