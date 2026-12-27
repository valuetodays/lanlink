//! Persistent packet-state directory primitives; no implicit initialization.
use super::{denied, effective_uid, private_dir};
use std::ffi::{CStr, c_char};
use std::fs::{self, DirBuilder, File};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};

// Linux x86_64 libc passwd ABI. getpwuid_r avoids process-global storage.
#[repr(C)]
struct Passwd {
    name: *mut c_char,
    passwd: *mut c_char,
    uid: u32,
    gid: u32,
    gecos: *mut c_char,
    dir: *mut c_char,
    shell: *mut c_char,
}

unsafe extern "C" {
    fn getpwuid_r(
        uid: u32,
        pwd: *mut Passwd,
        buf: *mut c_char,
        size: usize,
        result: *mut *mut Passwd,
    ) -> i32;
}

fn account_home() -> io::Result<PathBuf> {
    let uid = effective_uid();
    let mut storage = vec![0u8; 65_536];
    let mut pwd = std::mem::MaybeUninit::<Passwd>::uninit();
    let mut result = std::ptr::null_mut();
    // SAFETY: writable, aligned passwd and bounded buffer; result lives until
    // the copied home pathname is obtained.
    let error = unsafe {
        getpwuid_r(
            uid,
            pwd.as_mut_ptr(),
            storage.as_mut_ptr().cast(),
            storage.len(),
            &mut result,
        )
    };
    if error != 0 {
        return Err(io::Error::from_raw_os_error(error));
    }
    if result.is_null() || !std::ptr::eq(result, pwd.as_ptr()) {
        return Err(denied());
    }
    // SAFETY: successful getpwuid_r initialized pwd; strings belong to storage.
    let pwd = unsafe { pwd.assume_init() };
    if pwd.uid != uid || pwd.dir.is_null() {
        return Err(denied());
    }
    // SAFETY: libc returned a terminated, live pathname in storage.
    let home = unsafe { CStr::from_ptr(pwd.dir) };
    let home = PathBuf::from(std::ffi::OsStr::from_bytes(home.to_bytes()));
    validate_home(&home, uid)?;
    Ok(home)
}

fn validate_home(home: &Path, uid: u32) -> io::Result<()> {
    if !home.is_absolute() || home == Path::new("/") {
        return Err(denied());
    }
    let metadata = fs::symlink_metadata(home)?;
    if !metadata.is_dir() || metadata.uid() != uid || metadata.mode() & 0o022 != 0 {
        return Err(denied());
    }
    // Reject redirected ancestors and directories writable by other users.
    for ancestor in home.ancestors().skip(1) {
        let metadata = fs::symlink_metadata(ancestor)?;
        if !metadata.is_dir()
            || (metadata.uid() != 0 && metadata.uid() != uid)
            || metadata.mode() & 0o022 != 0
        {
            return Err(denied());
        }
    }
    Ok(())
}

pub(crate) fn create_private(path: &Path, uid: u32) -> io::Result<()> {
    DirBuilder::new().mode(0o700).create(path)?;
    private_dir(path, uid)?;
    File::open(path.parent().ok_or_else(denied)?)?.sync_all()
}

/// Resolve the fixed account-owned location without HOME, XDG or runtime paths.
/// Does not create anything or infer first use.
pub fn packet_state_path() -> io::Result<PathBuf> {
    Ok(account_home()?.join(".lanlink-packet-state-v1"))
}

/// Explicit first-use directory creation only. Never accepts an existing path.
/// Caller must separately establish first-use authorization and daemon ownership.
pub fn create_packet_state_directory() -> io::Result<PathBuf> {
    let path = packet_state_path()?;
    create_private(&path, effective_uid())?;
    Ok(path)
}

/// Recovery validation only; no creation, chmod or repair.
pub fn verify_packet_state_directory() -> io::Result<PathBuf> {
    let path = packet_state_path()?;
    private_dir(&path, effective_uid())?;
    Ok(path)
}

/// Authenticate the actual opened journal file, not a pathname.
pub fn verify_journal_file(file: &File) -> io::Result<()> {
    let metadata = file.metadata()?;
    if !metadata.is_file()
        || metadata.uid() != effective_uid()
        || metadata.mode() & 0o7777 != 0o600
        || metadata.nlink() != 1
    {
        return Err(denied());
    }
    Ok(())
}

#[cfg(feature = "native-test-fixture")]
pub fn create_fixture_directory(path: &Path) -> io::Result<()> {
    create_private(path, effective_uid())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn account_path_has_fixed_location() {
        let path = packet_state_path().unwrap();
        assert!(path.is_absolute());
        assert_eq!(path.file_name().unwrap(), ".lanlink-packet-state-v1");
    }

    #[test]
    fn explicit_private_directory_refuses_existing_and_insecure_paths() {
        let root = std::env::temp_dir().join(format!("lanlink-state-linux-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.join("state");
        let uid = effective_uid();
        assert!(private_dir(&path, uid).is_err());
        create_private(&path, uid).unwrap();
        assert!(create_private(&path, uid).is_err());
        assert!(private_dir(&path, uid).is_ok());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(private_dir(&path, uid).is_err());
        let journal = path.join("journal");
        let file = File::create(&journal).unwrap();
        fs::set_permissions(&journal, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(verify_journal_file(&file).is_err());
        fs::set_permissions(&journal, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(verify_journal_file(&file).is_ok());
        drop(file);
        symlink(&path, root.join("alias")).unwrap();
        assert!(private_dir(&root.join("alias"), uid).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
