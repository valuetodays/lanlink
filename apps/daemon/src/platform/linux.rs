use crate::STOP;
use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

unsafe extern "C" {
    fn geteuid() -> u32;
    fn signal(number: i32, handler: extern "C" fn(i32)) -> usize;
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
    if let Some(value) = std::env::var_os("XDG_RUNTIME_DIR") {
        let path = PathBuf::from(value);
        if !path.is_absolute() {
            return Err(denied());
        }
        // Reject symlink and untrusted writable ancestors before using the
        // configured directory. /tmp is allowed only as root-owned sticky.
        for ancestor in path.ancestors() {
            let metadata = fs::symlink_metadata(ancestor)?;
            if !metadata.is_dir() || (metadata.uid() != uid && metadata.uid() != 0) {
                return Err(denied());
            }
            if metadata.mode() & 0o022 != 0
                && !(ancestor == Path::new("/tmp")
                    && metadata.uid() == 0
                    && metadata.mode() & 0o1000 != 0)
            {
                return Err(denied());
            }
        }
        private_dir(&path, uid)?;
        let directory = path.join("lanlink");
        create_private(&directory, uid)?;
        return Ok(directory);
    }
    let tmp = fs::symlink_metadata("/tmp")?;
    if !tmp.is_dir() || tmp.uid() != 0 || tmp.mode() & 0o1000 == 0 {
        return Err(denied());
    }
    let directory = PathBuf::from(format!("/tmp/lanlink-{uid}"));
    create_private(&directory, uid)?;
    Ok(directory)
}

pub struct Instance {
    // Keep the file and kernel lock alive. Never unlink the lock inode:
    // another process may already have opened it and be attempting to lock.
    _lock: File,
}

impl Instance {
    pub fn acquire(namespace: &str) -> io::Result<Self> {
        // SAFETY: geteuid has no arguments and returns the effective UID.
        let uid = unsafe { geteuid() };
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
            Ok(()) => Ok(Self { _lock: lock }),
            Err(TryLockError::WouldBlock) => Err(io::Error::from(io::ErrorKind::AddrInUse)),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }
}
