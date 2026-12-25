//! Linux x86_64 native endpoint primitives shared by client and daemon.
pub mod packet_state;
use crate::{Method, protocol_error};
use lanlink_core::ipc::{self, CONNECT_BUDGET, ErrorCode, FRAME_BUDGET, State};
use std::fs;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

unsafe extern "C" {
    fn geteuid() -> u32;
    fn socket(domain: i32, kind: i32, protocol: i32) -> i32;
    fn connect(fd: i32, address: *const UnixAddress, length: u32) -> i32;
    fn getsockopt(fd: i32, level: i32, name: i32, value: *mut Peer, length: *mut u32) -> i32;
}

pub fn denied() -> io::Error {
    io::Error::from(io::ErrorKind::PermissionDenied)
}

pub fn private_dir(path: &Path, uid: u32) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || metadata.uid() != uid || metadata.mode() & 0o7777 != 0o700 {
        return Err(denied());
    }
    Ok(())
}

pub fn runtime_path(uid: u32) -> io::Result<PathBuf> {
    // One location regardless of login session or process environment.
    let tmp = fs::symlink_metadata("/tmp")?;
    if !tmp.is_dir() || tmp.uid() != 0 || tmp.mode() & 0o1000 == 0 {
        return Err(denied());
    }
    Ok(PathBuf::from(format!("/tmp/lanlink-{uid}")))
}

// Linux x86_64 ABI (the supported target).
#[repr(C)]
struct UnixAddress {
    family: u16,
    path: [u8; 108],
}

#[repr(C)]
struct Peer {
    pid: i32,
    uid: u32,
    gid: u32,
}

pub fn effective_uid() -> u32 {
    // SAFETY: geteuid has no arguments and returns the effective UID.
    unsafe { geteuid() }
}

pub fn verify_peer(stream: &UnixStream, uid: u32) -> io::Result<()> {
    let mut peer = Peer {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut length = std::mem::size_of::<Peer>() as u32;
    // SAFETY: initialized ucred buffer and size, valid connected fd;
    // SOL_SOCKET=1, SO_PEERCRED=17 on Linux x86_64.
    if unsafe { getsockopt(stream.as_raw_fd(), 1, 17, &mut peer, &mut length) } != 0 {
        return Err(io::Error::last_os_error());
    }
    if length != std::mem::size_of::<Peer>() as u32 || peer.uid != uid {
        return Err(denied());
    }
    Ok(())
}

fn address(path: &Path) -> io::Result<(UnixAddress, u32)> {
    let bytes = path.as_os_str().as_bytes();
    if bytes.is_empty() || bytes.len() >= 108 || bytes.contains(&0) {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let mut address = UnixAddress {
        family: 1, // AF_UNIX
        path: [0; 108],
    };
    address.path[..bytes.len()].copy_from_slice(bytes);
    Ok((address, (2 + bytes.len() + 1) as u32))
}

// One nonblocking connect attempt. EAGAIN/other errors are never interpreted
// as proof of a stale socket. A full backlog must not hang daemon startup.
pub fn probe_connect(path: &Path) -> io::Result<UnixStream> {
    let (address, length) = address(path)?;
    // SAFETY: AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC.
    let fd = unsafe { socket(1, 1 | 0x800 | 0x80000, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful socket returns a uniquely owned fd.
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    // SAFETY: initialized sockaddr_un of the supplied byte length; fd is live.
    if unsafe { connect(fd.as_raw_fd(), &address, length) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(UnixStream::from(fd))
}

pub fn socket_metadata(path: &Path, uid: u32) -> io::Result<fs::Metadata> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.file_type().is_socket() || metadata.uid() != uid || metadata.nlink() != 1 {
        return Err(denied());
    }
    Ok(metadata)
}

pub fn validate_address(path: &Path) -> io::Result<()> {
    address(path).map(|_| ())
}

fn connect_error(error: io::Error) -> ErrorCode {
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => ErrorCode::NotRunning,
        io::ErrorKind::PermissionDenied => ErrorCode::AccessDenied,
        io::ErrorKind::TimedOut => ErrorCode::Timeout,
        _ => ErrorCode::Internal,
    }
}

fn pause(deadline: Instant) {
    thread::sleep(
        deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(5)),
    );
}

fn connect_endpoint(directory: &Path, uid: u32, deadline: Instant) -> io::Result<UnixStream> {
    connect_named_endpoint(directory, uid, "v1", deadline)
}

fn connect_named_endpoint(
    directory: &Path,
    uid: u32,
    namespace: &str,
    deadline: Instant,
) -> io::Result<UnixStream> {
    let path = directory.join(format!("{namespace}.sock"));
    loop {
        if Instant::now() >= deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        private_dir(directory, uid)?;
        if socket_metadata(&path, uid)?.mode() & 0o7777 != 0o600 {
            return Err(denied());
        }
        match probe_connect(&path) {
            Ok(stream) => {
                // Kernel credentials on the connected fd, not merely the
                // owner of the pathname. Failure to establish identity is fatal.
                verify_peer(&stream, uid).map_err(|_| denied())?;
                if Instant::now() >= deadline {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                return Ok(stream);
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                pause(deadline);
            }
            Err(error) => return Err(error),
        }
    }
}

pub(crate) type Connection = UnixStream;

pub(crate) fn subscription_connect(deadline: Instant) -> Result<Connection, ErrorCode> {
    let uid = effective_uid();
    let directory = runtime_path(uid).map_err(connect_error)?;
    connect_endpoint(&directory, uid, deadline).map_err(connect_error)
}

#[cfg(feature = "native-test-fixture")]
pub(crate) fn fixture_connect(namespace: &str, deadline: Instant) -> Result<Connection, ErrorCode> {
    let uid = effective_uid();
    let directory = runtime_path(uid).map_err(connect_error)?;
    connect_named_endpoint(&directory, uid, namespace, deadline).map_err(connect_error)
}

pub(crate) fn subscription_transfer(
    stream: &mut Connection,
    buffer: &mut [u8],
    write: bool,
    stop: &AtomicBool,
    deadline: Option<Instant>,
) -> io::Result<usize> {
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if deadline.is_some_and(|end| Instant::now() >= end) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let result = if write {
            stream.write(buffer)
        } else {
            stream.read(buffer)
        };
        match result {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                pause(deadline.unwrap_or_else(|| Instant::now() + Duration::from_millis(5)));
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            other => return other,
        }
    }
}

fn exchange(
    mut stream: UnixStream,
    method: Method,
    request_id: &str,
    payload: &[u8],
    deadline: Instant,
) -> Result<State, ErrorCode> {
    crate::exchange(
        method,
        request_id,
        payload,
        deadline,
        |buffer, write, deadline| {
            loop {
                if Instant::now() >= deadline {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                let result = if write {
                    stream.write(buffer)
                } else {
                    stream.read(buffer)
                };
                match result {
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => pause(deadline),
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    other => return other,
                }
            }
        },
    )
}

pub(crate) fn request(
    method: Method,
    request_id: &str,
    outer: Instant,
) -> Result<State, ErrorCode> {
    let payload = ipc::encode_request(request_id, method.as_str()).map_err(protocol_error)?;
    let deadline = (Instant::now() + CONNECT_BUDGET).min(outer);
    if Instant::now() >= deadline {
        return Err(ErrorCode::Timeout);
    }
    let uid = effective_uid();
    let directory = runtime_path(uid).map_err(connect_error)?;
    let stream = connect_endpoint(&directory, uid, deadline).map_err(connect_error)?;
    exchange(
        stream,
        method,
        request_id,
        &payload,
        (Instant::now() + FRAME_BUDGET).min(outer),
    )
}

#[cfg(test)]
mod tests;
