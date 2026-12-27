//! The GUI owner holds the directory's instance lock throughout each operation.
use super::Failure;
use super::model::{LIMIT, Preferences};
use lanlink_ipc::private_fs;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

const NAME: &str = "settings.json";
static NEXT: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Default)]
pub(super) struct Document {
    pub(super) value: Preferences,
    original: Option<Vec<u8>>,
}

fn read(directory: &Path) -> Result<Option<Vec<u8>>, Failure> {
    match directory.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(Failure::Access),
        Ok(_) => private_fs::verify_directory(directory)?,
    }
    let path = directory.join(NAME);
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Ok(meta) if meta.is_file() => {}
        _ => return Err(Failure::Access),
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let file = options.open(path)?;
    private_fs::verify_file(&file)?;
    let mut bytes = Vec::new();
    file.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > LIMIT {
        return Err(Failure::Invalid);
    }
    Ok(Some(bytes))
}

impl Document {
    pub(super) fn exists(&self) -> bool {
        self.original.is_some()
    }

    pub(super) fn load(directory: &Path) -> Result<Self, Failure> {
        let original = read(directory)?;
        let value = original
            .as_deref()
            .map(Preferences::decode)
            .transpose()?
            .unwrap_or_default();
        Ok(Self { value, original })
    }

    pub(super) fn save(self, directory: &Path) -> Result<Self, Failure> {
        self.replace(directory, |from, to| fs::rename(from, to))
    }

    fn replace(
        mut self,
        directory: &Path,
        publish: impl FnOnce(&Path, &Path) -> io::Result<()>,
    ) -> Result<Self, Failure> {
        let bytes = self.value.encode()?;
        if read(directory)? != self.original {
            return Err(Failure::Changed);
        }
        if !directory.try_exists()? {
            private_fs::create_directory(directory)?;
        }
        private_fs::verify_directory(directory)?;
        let (tmp, mut file) = temporary(directory)?;
        let result = (|| {
            private_fs::verify_file(&file)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            if read(directory)? != self.original {
                return Err(Failure::Changed);
            }
            publish(&tmp, &directory.join(NAME))?;
            Ok(())
        })();
        if let Err(error) = result {
            let _ = fs::remove_file(tmp);
            return Err(error);
        }
        #[cfg(target_os = "linux")]
        if File::open(directory)
            .and_then(|dir| dir.sync_all())
            .is_err()
        {
            return Err(Failure::Sync);
        }
        self.original = Some(bytes);
        Ok(self)
    }
}

fn temporary(directory: &Path) -> io::Result<(std::path::PathBuf, File)> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    for _ in 0..8 {
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = directory.join(format!("settings-{}-{seq}.tmp", std::process::id()));
        match options.open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests;
