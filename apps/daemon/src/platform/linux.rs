use crate::{STOP, control};
use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

unsafe extern "C" {
    fn geteuid() -> u32;
    fn signal(number: i32, handler: extern "C" fn(i32)) -> usize;
    fn socket(domain: i32, kind: i32, protocol: i32) -> i32;
    fn connect(fd: i32, address: *const UnixAddress, length: u32) -> i32;
    fn getsockopt(fd: i32, level: i32, name: i32, value: *mut Peer, length: *mut u32) -> i32;
}

extern "C" fn stop_handler(_: i32) {
    STOP.store(true, Ordering::Relaxed);
}

pub fn install_stop_handler() -> io::Result<()> {
    // SAFETY: static handler only stores to a lock-free atomic bool.
    // SIGINT and SIGTERM are 2 and 15 on supported Linux targets.
    for number in [2, 15] {
        if unsafe { signal(number, stop_handler) } == usize::MAX {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

fn denied() -> io::Error {
    io::Error::from(io::ErrorKind::PermissionDenied)
}

fn private_dir(path: &Path, uid: u32) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || metadata.uid() != uid || metadata.mode() & 0o7777 != 0o700 {
        return Err(denied());
    }
    Ok(())
}

fn create_private(path: &Path, uid: u32) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    private_dir(path, uid)
}

fn runtime_dir(uid: u32) -> io::Result<PathBuf> {
    // One location regardless of login session or process environment.
    // /tmp must be root-owned and sticky; the child must be private.
    let tmp = fs::symlink_metadata("/tmp")?;
    if !tmp.is_dir() || tmp.uid() != 0 || tmp.mode() & 0o1000 == 0 {
        return Err(denied());
    }
    let directory = PathBuf::from(format!("/tmp/lanlink-{uid}"));
    create_private(&directory, uid)?;
    Ok(directory)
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

fn effective_uid() -> u32 {
    // SAFETY: geteuid has no arguments and returns the effective UID.
    unsafe { geteuid() }
}

fn verify_peer(stream: &UnixStream, uid: u32) -> io::Result<()> {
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
fn probe_connect(path: &Path) -> io::Result<UnixStream> {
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

fn socket_metadata(path: &Path, uid: u32) -> io::Result<fs::Metadata> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.file_type().is_socket() || metadata.uid() != uid || metadata.nlink() != 1 {
        return Err(denied());
    }
    Ok(metadata)
}

fn same_inode(first: &fs::Metadata, second: &fs::Metadata) -> bool {
    first.dev() == second.dev() && first.ino() == second.ino()
}

// Called only after locking the canonical per-user inode.
fn remove_stale(path: &Path, uid: u32) -> io::Result<()> {
    let metadata = match socket_metadata(path, uid) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    // A successful or indeterminate probe must preserve the endpoint.
    match probe_connect(path) {
        Err(error) if error.kind() == io::ErrorKind::ConnectionRefused => {}
        _ => return Err(io::Error::from(io::ErrorKind::AddrInUse)),
    }
    if !same_inode(&metadata, &socket_metadata(path, uid)?) {
        return Err(denied());
    }
    fs::remove_file(path)
}

struct SocketPath {
    path: PathBuf,
    metadata: fs::Metadata,
    uid: u32,
}

impl Drop for SocketPath {
    fn drop(&mut self) {
        // Never remove a replacement inode, symlink or other file type.
        if let Ok(current) = socket_metadata(&self.path, self.uid)
            && same_inode(&self.metadata, &current)
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub struct Instance {
    // Struct field drop order: close listener, remove its pathname, then
    // release lock. Never unlink the lock inode.
    listener: UnixListener,
    _socket_path: SocketPath,
    _lock: File,
    uid: u32,
}

impl Instance {
    pub fn acquire(namespace: &str) -> io::Result<Self> {
        let uid = effective_uid();
        let directory = runtime_dir(uid)?;
        let path = directory.join(format!("{namespace}.lock"));
        // O_NOFOLLOW | O_NONBLOCK: reject links and avoid blocking on a FIFO.
        // These constants are Linux x86_64 values (the supported target).
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(0x20000 | 0x800)
            .open(path)?;
        let metadata = lock.metadata()?;
        if !metadata.is_file()
            || metadata.uid() != uid
            || metadata.mode() & 0o7777 != 0o600
            || metadata.nlink() != 1
        {
            return Err(denied());
        }
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(io::Error::from(io::ErrorKind::AddrInUse));
            }
            Err(TryLockError::Error(error)) => return Err(error),
        }
        let path = directory.join(format!("{namespace}.sock"));
        address(&path)?;
        remove_stale(&path, uid)?;
        let listener = UnixListener::bind(&path)?;
        let socket_path = SocketPath {
            metadata: socket_metadata(&path, uid)?,
            path,
            uid,
        };
        fs::set_permissions(&socket_path.path, fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            _socket_path: socket_path,
            _lock: lock,
            uid,
        })
    }

    fn accept(&self) -> io::Result<Option<UnixStream>> {
        match self.listener.accept() {
            Ok((stream, _)) => {
                verify_peer(&stream, self.uid)?;
                stream.set_nonblocking(true)?;
                Ok(Some(stream))
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn poll(&mut self) -> io::Result<()> {
        match self.accept() {
            Ok(Some(mut stream)) => {
                let result = control::serve(|buffer, write, deadline| {
                    loop {
                        if STOP.load(Ordering::Relaxed) {
                            return Err(io::Error::from(io::ErrorKind::Interrupted));
                        }
                        if Instant::now() >= deadline {
                            return Err(io::Error::from(io::ErrorKind::TimedOut));
                        }
                        let result = if write {
                            stream.write(buffer)
                        } else {
                            stream.read(buffer)
                        };
                        match result {
                            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                                thread::sleep(Duration::from_millis(5));
                            }
                            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                            other => return other,
                        }
                    }
                });
                if matches!(result, Ok(true)) {
                    STOP.store(true, Ordering::Relaxed);
                }
                Ok(())
            }
            Ok(None) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => Ok(()),
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn namespace(case: &str) -> String {
        format!("test-{}-{case}", std::process::id())
    }

    fn endpoint(name: &str) -> PathBuf {
        runtime_dir(effective_uid())
            .unwrap()
            .join(format!("{name}.sock"))
    }

    #[test]
    fn native_socket_and_peer_credentials() {
        let name = namespace("peer");
        let instance = Instance::acquire(&name).unwrap();
        let path = endpoint(&name);
        assert_eq!(fs::symlink_metadata(&path).unwrap().mode() & 0o777, 0o600);
        assert!(instance.accept().unwrap().is_none());

        let mut client = probe_connect(&path).unwrap();
        verify_peer(&client, effective_uid()).unwrap();
        assert_eq!(
            verify_peer(&client, effective_uid() ^ 1)
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        let mut server = instance.accept().unwrap().unwrap();
        // Small synthetic byte exchange over actual authenticated stream.
        client.write_all(b"ping").unwrap();
        let mut bytes = [0; 4];
        server.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"ping");
        server.write_all(b"pong").unwrap();
        client.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"pong");
        drop(instance);
        assert!(!path.exists());
    }

    #[test]
    fn stale_socket_is_recovered_but_live_socket_is_preserved() {
        let name = namespace("stale");
        let path = endpoint(&name);
        let live = UnixListener::bind(&path).unwrap();
        let metadata = fs::symlink_metadata(&path).unwrap();
        assert_eq!(
            Instance::acquire(&name).err().unwrap().kind(),
            io::ErrorKind::AddrInUse
        );
        assert!(same_inode(&metadata, &fs::symlink_metadata(&path).unwrap()));
        drop(live);
        let instance = Instance::acquire(&name).unwrap();
        assert!(path.exists());
        drop(instance);
        assert!(!path.exists());
    }

    #[test]
    fn unexpected_path_types_are_not_removed() {
        let name = namespace("malicious");
        let path = endpoint(&name);
        fs::write(&path, b"fixture").unwrap();
        assert_eq!(
            Instance::acquire(&name).err().unwrap().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert_eq!(fs::read(&path).unwrap(), b"fixture");
        fs::remove_file(&path).unwrap();
        symlink("/dev/null", &path).unwrap();
        assert_eq!(
            Instance::acquire(&name).err().unwrap().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(
            fs::symlink_metadata(&path)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        fs::remove_file(&path).unwrap();
    }
}
