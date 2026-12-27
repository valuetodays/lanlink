//! Independent Desktop lock. A second launch can only request a restore.
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

pub(super) struct Owner {
    _lock: File,
    pub(super) directory: PathBuf,
}

fn directory() -> io::Result<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|path| path.join("LanLink"));
    #[cfg(unix)]
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            let home = std::env::var_os("HOME")?;
            Some(PathBuf::from(home).join(".local/state"))
        })
        .map(|path| path.join("lanlink"));
    let base = base
        .filter(|path| path.is_absolute())
        .ok_or(io::ErrorKind::InvalidInput)?;
    let path = base.join("desktop");
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(&path)?;
    #[cfg(target_os = "linux")]
    lanlink_ipc::linux::private_dir(&path, lanlink_ipc::linux::effective_uid())?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let metadata = path.symlink_metadata()?;
        if !metadata.is_dir() || metadata.file_attributes() & 0x400 != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(path)
}

fn acquire(directory: PathBuf) -> io::Result<Option<Owner>> {
    let path = directory.join("instance.lock");
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        _ => return Err(io::ErrorKind::InvalidData.into()),
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Share read and write but prevent deletion while the owner is live.
        options.share_mode(3);
    }
    let lock = options.open(path)?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(Owner {
            _lock: lock,
            directory,
        })),
        Err(TryLockError::WouldBlock) => {
            let marker = directory.join("restore");
            match fs::create_dir(&marker) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    match marker.symlink_metadata() {
                        Ok(meta) if meta.is_dir() => {}
                        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                        _ => return Err(io::ErrorKind::InvalidData.into()),
                    }
                }
                Err(e) => return Err(e),
            }
            Ok(None)
        }
        Err(TryLockError::Error(error)) => Err(error),
    }
}

pub(super) fn launch() -> io::Result<Option<Owner>> {
    acquire(directory()?)
}

pub(super) fn take_restore(directory: &Path) -> io::Result<bool> {
    match fs::remove_dir(directory.join("restore")) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests;
