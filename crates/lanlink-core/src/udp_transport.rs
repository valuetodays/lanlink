//! IPv4 UDP datagram transport, restricted to loopback in P02.03.
//! No discovery scheduling, peer identity, broadcast, or daemon lifecycle.

use crate::ipmsg_discovery::MAX_DATAGRAM_BYTES;
use std::io;
use std::net::{SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Larger than any ordinary IPv4 UDP payload (65507 bytes).
const RECEIVE_BUFFER_BYTES: usize = 65_535;
const CANCEL_POLL: Duration = Duration::from_millis(50);
pub const MAX_RECEIVE_WAIT: Duration = Duration::from_secs(30);
const SEND_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(Debug, PartialEq, Eq)]
pub struct Datagram {
    pub source: SocketAddrV4,
    pub bytes: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReceiveOutcome {
    Datagram(Datagram),
    Oversized { source: SocketAddrV4, bytes: usize },
    Timeout,
    Cancelled,
}

pub struct UdpTransport {
    socket: UdpSocket,
    buffer: Vec<u8>,
    local_addr: SocketAddrV4,
}

fn ipv4(addr: SocketAddr) -> io::Result<SocketAddrV4> {
    match addr {
        SocketAddr::V4(addr) => Ok(addr),
        SocketAddr::V6(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "expected IPv4 socket address",
        )),
    }
}

impl UdpTransport {
    /// The caller must explicitly bind an IPv4 loopback address; port zero
    /// requests an OS-assigned port. No wildcard bind or reuse options.
    pub fn bind(address: SocketAddrV4) -> io::Result<Self> {
        if !address.ip().is_loopback() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "P02.03 bind requires loopback",
            ));
        }
        let socket = UdpSocket::bind(address)?;
        socket.set_broadcast(false)?;
        socket.set_write_timeout(Some(SEND_TIMEOUT))?;
        let local_addr = ipv4(socket.local_addr()?)?;
        Ok(Self {
            socket,
            buffer: vec![0; RECEIVE_BUFFER_BYTES],
            local_addr,
        })
    }

    pub fn local_addr(&self) -> SocketAddrV4 {
        self.local_addr
    }

    /// Send exactly one complete datagram. A successful send does not prove
    /// receipt. No retries; zero-length UDP datagrams are legal at this layer.
    pub fn send_to(&self, bytes: &[u8], destination: SocketAddrV4) -> io::Result<()> {
        if !destination.ip().is_loopback() || destination.port() == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "P02.03 destination requires loopback and nonzero port",
            ));
        }
        if bytes.len() > MAX_DATAGRAM_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "datagram exceeds protocol limit",
            ));
        }
        let sent = self.socket.send_to(bytes, destination)?;
        if sent != bytes.len() {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "incomplete datagram send",
            ));
        }
        Ok(())
    }

    /// Receive at most one datagram or rejection. Cancellation is cooperative
    /// and checked before each bounded blocking wait and after receiving.
    /// Zero wait returns Timeout (unless already cancelled), without reading.
    /// OS timeout/scheduling granularity can extend a final blocking call.
    pub fn receive(
        &mut self,
        timeout: Duration,
        cancelled: &AtomicBool,
    ) -> io::Result<ReceiveOutcome> {
        if timeout > MAX_RECEIVE_WAIT {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "receive timeout exceeds limit",
            ));
        }
        let started = Instant::now();
        loop {
            if cancelled.load(Ordering::Acquire) {
                return Ok(ReceiveOutcome::Cancelled);
            }
            let remaining = timeout.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                return Ok(ReceiveOutcome::Timeout);
            }
            // Some OS timeout APIs have millisecond resolution. Never
            // pass a positive sub-millisecond duration that can round to zero.
            let slice = remaining.min(CANCEL_POLL).max(Duration::from_millis(1));
            self.socket.set_read_timeout(Some(slice))?;
            match self.socket.recv_from(&mut self.buffer) {
                Ok((size, source)) => {
                    if cancelled.load(Ordering::Acquire) {
                        return Ok(ReceiveOutcome::Cancelled);
                    }
                    let source = ipv4(source)?;
                    if !source.ip().is_loopback() || source.port() == 0 {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "unexpected non-loopback or zero-port source",
                        ));
                    }
                    // Full-size receive buffer avoids Unix truncation and
                    // Winsock WSAEMSGSIZE for ordinary IPv4 UDP. Never expose
                    // a prefix of an over-limit packet to the protocol parser.
                    if size > MAX_DATAGRAM_BYTES {
                        return Ok(ReceiveOutcome::Oversized {
                            source,
                            bytes: size,
                        });
                    }
                    return Ok(ReceiveOutcome::Datagram(Datagram {
                        source,
                        bytes: self.buffer[..size].to_vec(),
                    }));
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) => {}
                Err(error) => return Err(error),
            }
        }
    }
}
