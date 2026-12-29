use crate::STOP;
use crate::discovery::{DiscoveryOwner, Source};
#[cfg(test)]
use crate::session::PeerFixture;
use crate::session::{Progress, Session, Transport, UsersOwner};
use crate::text_delivery::connection::Endpoint;
use lanlink_core::peer_table::PeerTable;
use lanlink_core::subscriptions::Hub;
use lanlink_ipc::linux::{
    denied, effective_uid, private_dir, probe_connect, runtime_path, socket_metadata,
    validate_address, verify_peer,
};
use std::ffi::{CString, c_char};
use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

unsafe extern "C" {
    fn setsid() -> i32;
    fn signal(number: i32, handler: extern "C" fn(i32)) -> usize;
    fn renameat2(
        olddirfd: i32,
        oldpath: *const c_char,
        newdirfd: i32,
        newpath: *const c_char,
        flags: u32,
    ) -> i32;
}

extern "C" fn stop_handler(_: i32) {
    STOP.store(true, Ordering::Relaxed);
}

pub fn prepare(background: bool) -> io::Result<()> {
    // SAFETY: setsid takes no arguments and changes only this process session.
    if background && unsafe { setsid() } == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: static handler only stores to a lock-free atomic bool.
    // SIGINT and SIGTERM are 2 and 15 on supported Linux targets.
    for number in [2, 15] {
        if unsafe { signal(number, stop_handler) } == usize::MAX {
            return Err(io::Error::last_os_error());
        }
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
    let directory = runtime_path(uid)?;
    create_private(&directory, uid)?;
    Ok(directory)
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

impl SocketPath {
    // Prepare under a noncanonical name while holding the ownership lock.
    // Client probes cannot see the bind/chmod permission transition.
    fn prepare(path: PathBuf, uid: u32) -> io::Result<(UnixListener, Self)> {
        validate_address(&path)?;
        remove_stale(&path, uid)?;
        let listener = UnixListener::bind(&path)?;
        let socket_path = Self {
            metadata: socket_metadata(&path, uid)?,
            path,
            uid,
        };
        fs::set_permissions(&socket_path.path, fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        Ok((listener, socket_path))
    }

    fn publish(mut self, path: PathBuf) -> io::Result<Self> {
        let metadata = socket_metadata(&self.path, self.uid)?;
        if !same_inode(&self.metadata, &metadata) || metadata.mode() & 0o7777 != 0o600 {
            return Err(denied());
        }
        let old = CString::new(self.path.as_os_str().as_bytes())
            .map_err(|_| io::ErrorKind::InvalidInput)?;
        let new =
            CString::new(path.as_os_str().as_bytes()).map_err(|_| io::ErrorKind::InvalidInput)?;
        // Linux x86_64: AT_FDCWD=-100, RENAME_NOREPLACE=1. Never overwrite
        // any newly appeared target; no non-atomic fallback.
        // SAFETY: both paths are live, NUL-terminated C strings.
        if unsafe { renameat2(-100, old.as_ptr(), -100, new.as_ptr(), 1) } != 0 {
            return Err(io::Error::last_os_error());
        }
        self.path = path;
        Ok(self)
    }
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

fn nonblocking(result: io::Result<usize>) -> io::Result<Option<usize>> {
    match result {
        Ok(count) => Ok(Some(count)),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

impl Transport for UnixStream {
    const DRAIN: bool = false;

    fn poll_read(&mut self, buffer: &mut [u8]) -> io::Result<Option<usize>> {
        nonblocking(self.read(buffer))
    }

    fn poll_write(&mut self, buffer: &[u8]) -> io::Result<Option<usize>> {
        nonblocking(self.write(buffer))
    }
}

const MAX_CONNECTIONS: usize = 32;

// Only constructed after successful exclusive acquisition. Explicitly
// unlock the open file description even if a concurrent spawn inherited a
// descriptor until exec; closing only our descriptor would leave it locked.
struct OwnershipLock(File);

impl OwnershipLock {
    fn acquire(path: &Path, uid: u32) -> io::Result<Self> {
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
        Ok(Self(lock))
    }
}

impl Drop for OwnershipLock {
    fn drop(&mut self) {
        // Best effort in Drop; closing the file remains the fallback.
        let _ = self.0.unlock();
    }
}

pub struct Instance {
    // Close connections and listener before removing socket and releasing lock.
    sessions: Vec<Session<UnixStream>>,
    pub(super) hub: Hub,
    users: UsersOwner,
    #[cfg(test)]
    peer_fixture: PeerFixture,
    fixture_tick: Option<Instant>,
    listener: UnixListener,
    _socket_path: SocketPath,
    _lock: OwnershipLock,
    uid: u32,
}

impl Instance {
    pub fn acquire(namespace: &str) -> io::Result<Self> {
        let uid = effective_uid();
        let directory = runtime_dir(uid)?;
        let lock = OwnershipLock::acquire(&directory.join(format!("{namespace}.lock")), uid)?;
        Self::bind_locked(&directory, namespace, uid, lock)
    }

    fn bind_locked(
        directory: &Path,
        namespace: &str,
        uid: u32,
        lock: OwnershipLock,
    ) -> io::Result<Self> {
        let path = directory.join(format!("{namespace}.sock"));
        validate_address(&path)?;
        remove_stale(&path, uid)?;
        let staging = directory.join(format!("{namespace}.tmp"));
        let (listener, socket_path) = SocketPath::prepare(staging, uid)?;
        let socket_path = socket_path.publish(path)?;
        Ok(Self {
            sessions: Vec::new(),
            hub: Hub::default(),
            users: UsersOwner::default(),
            #[cfg(test)]
            peer_fixture: PeerFixture::default(),
            fixture_tick: (std::env::var_os("LANLINK_TEST_FIXTURE_EVENTS").as_deref()
                == Some(std::ffi::OsStr::new("1")))
            .then(Instant::now),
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

    #[cfg(test)]
    pub fn install_snapshot_fixture(&mut self, table: lanlink_core::peer_table::PeerTable) {
        self.peer_fixture.install(table);
    }

    #[cfg(test)]
    pub fn fixture_users(&mut self) -> &mut UsersOwner {
        &mut self.users
    }

    #[cfg(test)]
    pub fn snapshot_active(&self) -> bool {
        self.users.fixture_active()
    }

    #[cfg(test)]
    pub fn poll(&mut self) -> io::Result<()> {
        self.poll_sessions(None, None)
    }

    pub fn poll_discovery(
        &mut self,
        discovery: &mut DiscoveryOwner<impl Source>,
    ) -> io::Result<bool> {
        if STOP.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let revoked = discovery.poll(&mut self.hub);
        self.poll_sessions(discovery.peers(), None)?;
        Ok(revoked)
    }

    pub(super) fn probe_text(&mut self) {
        for session in &mut self.sessions {
            session.probe_text();
        }
    }

    pub(super) fn poll_sessions(
        &mut self,
        peers: Option<&PeerTable>,
        bound: Option<Endpoint<'_>>,
    ) -> io::Result<()> {
        // Bound accept work, including rejected peers, to one batch per tick.
        for _ in 0..MAX_CONNECTIONS {
            if self.sessions.len() >= MAX_CONNECTIONS {
                break;
            }
            match self.accept() {
                Ok(Some(stream)) => self.sessions.push(Session::new(stream)),
                Ok(None) => break,
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {}
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        if bound.is_none()
            && let Some(next) = self.fixture_tick
            && Instant::now() >= next
        {
            // Explicitly enabled test source, fixed synthetic body, no catch-up
            // burst after a delay. Never emit simulated messages by default.
            self.hub
                .publish_fixture(&"synthetic-fixture ".repeat(400))
                .map_err(|_| io::Error::other("fixture event failed"))?;
            self.fixture_tick = Some(Instant::now() + Duration::from_millis(50));
        }
        #[cfg(test)]
        let peers = peers.or_else(|| self.peer_fixture.peers());
        let mut endpoint = bound.unwrap_or(Endpoint::Ordinary(&mut self.hub, peers));
        let mut index = 0;
        while index < self.sessions.len() {
            if STOP.load(Ordering::Relaxed) {
                break;
            }
            match self.sessions[index].poll_using(&mut endpoint, &mut self.users) {
                Ok(Progress::Pending) => index += 1,
                Ok(Progress::Stop) => {
                    STOP.store(true, Ordering::Relaxed);
                    break;
                }
                Ok(Progress::Close) | Err(_) => {
                    #[cfg(test)]
                    let before = (self.users.fixture_active(), std::time::Instant::now());
                    endpoint.release(self.sessions.swap_remove(index))?;
                    #[cfg(test)]
                    if before.0 && !self.users.fixture_active() {
                        use crate::snapshot_tests::timeline;
                        timeline::at("drop", before.1);
                        timeline::at("free", std::time::Instant::now());
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lanlink_core::ipc::ErrorCode;
    use lanlink_ipc::test_fixture::Connection;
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
    fn legacy_visible_intermediate_mode_is_denied() {
        let name = namespace("legacy-mode");
        let uid = effective_uid();
        let path = endpoint(&name);
        let _lock = OwnershipLock::acquire(&path.with_extension("lock"), uid).unwrap();
        let listener = UnixListener::bind(&path).unwrap();
        let guard = SocketPath {
            metadata: socket_metadata(&path, uid).unwrap(),
            path: path.clone(),
            uid,
        };
        // Force the old bind-before-chmod intermediate mode, regardless
        // of the test process's inherited umask.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(
            Connection::connect(&name),
            Err(ErrorCode::AccessDenied)
        ));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(Connection::connect(&name).is_ok());
        drop(listener);
        drop(guard);
        assert!(!path.exists());
    }

    #[test]
    fn prepared_socket_is_invisible_until_secure_publication() {
        let name = namespace("publish");
        let uid = effective_uid();
        let path = endpoint(&name);
        let staging = path.with_extension("tmp");
        let _lock = OwnershipLock::acquire(&path.with_extension("lock"), uid).unwrap();
        let (listener, guard) = SocketPath::prepare(staging.clone(), uid).unwrap();
        let prepared = socket_metadata(&staging, uid).unwrap();
        assert_eq!(prepared.mode() & 0o7777, 0o600);
        assert!(matches!(
            Connection::connect(&name),
            Err(ErrorCode::NotRunning)
        ));
        let guard = guard.publish(path.clone()).unwrap();
        assert!(!staging.exists());
        let published = socket_metadata(&path, uid).unwrap();
        assert!(same_inode(&prepared, &published));
        assert_eq!(published.mode() & 0o7777, 0o600);
        let client = Connection::connect(&name).unwrap();
        let (server, _) = listener.accept().unwrap();
        verify_peer(&server, uid).unwrap();
        drop(client);
        drop(server);
        drop(listener);
        drop(guard);
        assert!(!path.exists());
    }

    #[test]
    fn publication_does_not_replace_new_target() {
        let name = namespace("publish-conflict");
        let uid = effective_uid();
        let path = endpoint(&name);
        let staging = path.with_extension("tmp");
        let _lock = OwnershipLock::acquire(&path.with_extension("lock"), uid).unwrap();
        let (_listener, guard) = SocketPath::prepare(staging.clone(), uid).unwrap();
        fs::write(&path, b"fixture").unwrap();
        assert_eq!(
            guard.publish(path.clone()).err().unwrap().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert!(!staging.exists());
        assert_eq!(fs::read(&path).unwrap(), b"fixture");
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn stale_staging_recovers_but_live_and_unexpected_paths_are_preserved() {
        let name = namespace("staging-recovery");
        let path = endpoint(&name);
        let staging = path.with_extension("tmp");
        let live = UnixListener::bind(&staging).unwrap();
        let metadata = fs::symlink_metadata(&staging).unwrap();
        assert_eq!(
            Instance::acquire(&name).err().unwrap().kind(),
            io::ErrorKind::AddrInUse
        );
        assert!(same_inode(
            &metadata,
            &fs::symlink_metadata(&staging).unwrap()
        ));
        drop(live);
        let recovered = Instance::acquire(&name).unwrap();
        assert!(!staging.exists());
        assert!(path.exists());
        drop(recovered);
        assert!(!path.exists());

        symlink("/dev/null", &staging).unwrap();
        assert_eq!(
            Instance::acquire(&name).err().unwrap().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(
            fs::symlink_metadata(&staging)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        fs::remove_file(&staging).unwrap();
        let recovered = Instance::acquire(&name).unwrap();
        drop(recovered);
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
    fn ownership_released_even_with_duplicate_descriptor() {
        let name = namespace("duplicate-fd");
        let instance = Instance::acquire(&name).unwrap();
        // Like a descriptor inherited across fork before exec, this duplicate
        // shares the same open file description, including its flock.
        let duplicate = instance._lock.0.try_clone().unwrap();
        assert_eq!(
            Instance::acquire(&name).err().unwrap().kind(),
            io::ErrorKind::AddrInUse
        );
        drop(instance);
        assert!(!endpoint(&name).exists());
        let recovered = Instance::acquire(&name).expect("ownership must be explicitly released");
        // Closing the old duplicate must not release the new instance's lock.
        drop(duplicate);
        assert_eq!(
            Instance::acquire(&name).err().unwrap().kind(),
            io::ErrorKind::AddrInUse
        );
        drop(recovered);
        assert!(!endpoint(&name).exists());
    }

    #[test]
    fn startup_failure_releases_lock_even_with_duplicate_descriptor() {
        let name = namespace("duplicate-fd-failure");
        let uid = effective_uid();
        let directory = runtime_dir(uid).unwrap();
        let path = endpoint(&name);
        fs::write(&path, b"fixture").unwrap();
        let lock = OwnershipLock::acquire(&directory.join(format!("{name}.lock")), uid).unwrap();
        let duplicate = lock.0.try_clone().unwrap();
        assert_eq!(
            Instance::bind_locked(&directory, &name, uid, lock)
                .err()
                .unwrap()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        assert_eq!(
            Instance::acquire(&name).err().unwrap().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert_eq!(fs::read(&path).unwrap(), b"fixture");
        fs::remove_file(&path).unwrap();
        let recovered = Instance::acquire(&name).unwrap();
        drop(duplicate);
        assert_eq!(
            Instance::acquire(&name).err().unwrap().kind(),
            io::ErrorKind::AddrInUse
        );
        drop(recovered);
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
