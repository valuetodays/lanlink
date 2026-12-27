//! Native current-user persistent packet-state directory privileges.
use super::{Handle, LocalAllocation, SecurityAttributes, current_sid, sid_string, wide};
use std::ffi::{OsString, c_void};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf, Prefix};
use std::ptr::{null, null_mut};

#[repr(C)]
struct Guid {
    first: u32,
    second: u16,
    third: u16,
    tail: [u8; 8],
}

const LOCAL_APP_DATA: Guid = Guid {
    first: 0xf1b32785,
    second: 0x6fba,
    third: 0x4fcf,
    tail: [0x9d, 0x55, 0x7b, 0x8e, 0x7f, 0x15, 0x70, 0x91],
};

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetKnownFolderPath(
        folder: *const Guid,
        flags: u32,
        token: Handle,
        path: *mut *mut u16,
    ) -> i32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoTaskMemFree(memory: *mut c_void);
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateDirectoryW(path: *const u16, attributes: *const SecurityAttributes) -> i32;
    fn GetFileInformationByHandle(file: Handle, info: *mut FileInformation) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn GetSecurityDescriptorControl(
        descriptor: *mut c_void,
        control: *mut u16,
        revision: *mut u32,
    ) -> i32;
    fn GetAclInformation(acl: *mut c_void, info: *mut c_void, len: u32, class: i32) -> i32;
    fn GetAce(acl: *mut c_void, index: u32, ace: *mut *mut c_void) -> i32;
}

// BY_HANDLE_FILE_INFORMATION consists of 13 DWORDs (FILETIME is two).
#[repr(C)]
struct FileInformation {
    attributes: u32,
    times: [u32; 6],
    volume: u32,
    size: [u32; 2],
    links: u32,
    index: [u32; 2],
}

struct FolderAllocation(*mut u16);

impl Drop for FolderAllocation {
    fn drop(&mut self) {
        // SAFETY: SHGetKnownFolderPath transfers a CoTaskMem allocation.
        unsafe { CoTaskMemFree(self.0.cast()) };
    }
}

fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}

fn account_local_data() -> io::Result<PathBuf> {
    let mut path = null_mut();
    // SAFETY: valid GUID and output pointer, null token selects current user,
    // flags=0 requests the current known-folder mapping without creating it.
    let status = unsafe { SHGetKnownFolderPath(&LOCAL_APP_DATA, 0, null_mut(), &mut path) };
    let _allocation = FolderAllocation(path);
    if status < 0 || path.is_null() {
        return Err(denied());
    }
    let mut units = Vec::new();
    for index in 0..32_768 {
        // SAFETY: successful API returns a terminated UTF-16 path.
        let unit = unsafe { *path.add(index) };
        if unit == 0 {
            let path = PathBuf::from(OsString::from_wide(&units));
            validate_parent(&path)?;
            return Ok(path);
        }
        units.push(unit);
    }
    Err(denied())
}

pub(crate) fn validate_parent(path: &Path) -> io::Result<()> {
    if !path.is_absolute()
        || !matches!(
            path.components().next(),
            Some(Component::Prefix(prefix))
                if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        )
    {
        return Err(denied());
    }
    for ancestor in path.ancestors() {
        // Windows drive prefixes such as C: are not directories by themselves.
        if !ancestor.is_absolute() {
            continue;
        }
        let metadata = fs::symlink_metadata(ancestor)?;
        if !metadata.is_dir() || metadata.file_attributes() & 0x400 != 0 {
            return Err(denied());
        }
    }
    Ok(())
}

fn path_wide(path: &Path) -> io::Result<Vec<u16>> {
    let mut units: Vec<u16> = path.as_os_str().encode_wide().collect();
    if units.contains(&0) {
        return Err(denied());
    }
    units.push(0);
    Ok(units)
}

pub(crate) fn create_private(path: &Path) -> io::Result<()> {
    let sid = current_sid()?;
    // Protected DACL; only current user has full control. Children inherit
    // both file and directory permissions; no broad inherited parent ACL.
    let sddl = wide(&format!("O:{sid}D:P(A;OICI;FA;;;{sid})"));
    let mut descriptor = null_mut();
    // SAFETY: terminated SDDL; successful output is LocalFree-owned.
    if unsafe {
        super::ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1,
            &mut descriptor,
            null(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let _allocation = LocalAllocation(descriptor);
    let attributes = SecurityAttributes {
        length: std::mem::size_of::<SecurityAttributes>() as u32,
        descriptor,
        inherit_handle: 0,
    };
    let units = path_wide(path)?;
    // SAFETY: initialized descriptor and terminated pathname live through call.
    if unsafe { CreateDirectoryW(units.as_ptr(), &attributes) } == 0 {
        return Err(io::Error::last_os_error());
    }
    verify_private(path)
}

pub(crate) fn verify_private(path: &Path) -> io::Result<()> {
    // READ_CONTROL, BACKUP_SEMANTICS | OPEN_REPARSE_POINT. Inspect the opened
    // object, not a directory junction's target.
    let file = OpenOptions::new()
        .access_mode(0x0002_0000)
        .custom_flags(0x0220_0000)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_dir() || metadata.file_attributes() & 0x400 != 0 {
        return Err(denied());
    }
    verify_acl(&file, true)
}

/// Authenticate the actual locked journal file, including hard links.
pub fn verify_journal_file(file: &File) -> io::Result<()> {
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & 0x400 != 0 {
        return Err(denied());
    }
    let mut info = std::mem::MaybeUninit::<FileInformation>::uninit();
    // SAFETY: live handle and correctly sized/aligned writable native buffer.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful native call initialized the entire structure.
    if unsafe { info.assume_init() }.links != 1 {
        return Err(denied());
    }
    verify_acl(file, false)
}

fn verify_acl(file: &File, directory: bool) -> io::Result<()> {
    let mut owner = null_mut();
    let mut dacl = null_mut();
    let mut descriptor = null_mut();
    // SAFETY: live READ_CONTROL handle; owner and DACL point into returned
    // descriptor, released once with LocalFree.
    let result = unsafe {
        super::GetSecurityInfo(
            file.as_raw_handle(),
            1,
            5,
            &mut owner,
            null_mut(),
            &mut dacl,
            null_mut(),
            &mut descriptor,
        )
    };
    if result != 0 {
        return Err(io::Error::from_raw_os_error(result as i32));
    }
    let _allocation = LocalAllocation(descriptor);
    let sid = current_sid()?;
    if owner.is_null() || dacl.is_null() || sid_string(owner)? != sid {
        return Err(denied());
    }
    let mut control = 0u16;
    let mut revision = 0u32;
    // SAFETY: valid descriptor and output pointers.
    if unsafe { GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) } == 0
        || (directory && control & 0x1000 == 0)
    {
        return Err(denied());
    }
    // ACL_SIZE_INFORMATION: AceCount, AclBytesInUse, AclBytesFree.
    let mut info = [0u32; 3];
    // SAFETY: valid ACL, correctly sized writable output.
    if unsafe { GetAclInformation(dacl, info.as_mut_ptr().cast(), 12, 2) } == 0 || info[0] != 1 {
        return Err(denied());
    }
    let mut ace = null_mut();
    // SAFETY: ACL remains valid, index 0 exists.
    if unsafe { GetAce(dacl, 0, &mut ace) } == 0 || ace.is_null() {
        return Err(denied());
    }
    let bytes = ace.cast::<u8>();
    // SAFETY: ACE_HEADER is four bytes. Access-allowed type, inheritable
    // flags, length at least header + mask + minimal SID are required.
    let (kind, flags, size) = unsafe {
        (
            *bytes,
            *bytes.add(1),
            u16::from_le_bytes([*bytes.add(2), *bytes.add(3)]),
        )
    };
    let expected_flags = if directory { 3 } else { 0x10 };
    if kind != 0 || flags != expected_flags || size < 20 {
        return Err(denied());
    }
    // SAFETY: validated access-allowed ACE length; SID starts at offset 8
    // and is validated by the native ACL APIs.
    let mask = unsafe { std::ptr::read_unaligned(bytes.add(4).cast::<u32>()) };
    if mask != 0x001f_01ff || sid_string(unsafe { bytes.add(8).cast() })? != sid {
        return Err(denied());
    }
    Ok(())
}

/// Fixed native account location, independent of LOCALAPPDATA environment.
pub fn packet_state_path() -> io::Result<PathBuf> {
    Ok(account_local_data()?.join("LanLinkPacketState-v1"))
}

/// Explicit first-use directory creation. Caller establishes authorization
/// and daemon ownership; never modifies an existing directory.
pub fn create_packet_state_directory() -> io::Result<PathBuf> {
    let path = packet_state_path()?;
    create_private(&path)?;
    Ok(path)
}

/// Recovery validation only; no creation or ACL repair.
pub fn verify_packet_state_directory() -> io::Result<PathBuf> {
    let path = packet_state_path()?;
    verify_private(&path)?;
    Ok(path)
}

#[cfg(feature = "native-test-fixture")]
pub fn create_fixture_directory(path: &Path) -> io::Result<()> {
    create_private(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_path_has_fixed_location() {
        let path = packet_state_path().unwrap();
        assert!(path.is_absolute());
        assert_eq!(path.file_name().unwrap(), "LanLinkPacketState-v1");
    }

    #[test]
    fn explicit_private_directory_refuses_existing_and_inherited_acl() {
        let root = std::env::temp_dir().join(format!("lanlink-state-win-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.join("state");
        assert!(verify_private(&path).is_err());
        create_private(&path).unwrap();
        assert!(create_private(&path).is_err());
        assert!(verify_private(&path).is_ok());
        let broad = root.join("inherited");
        fs::create_dir(&broad).unwrap();
        assert!(verify_private(&broad).is_err());
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(broad.join("journal"))
            .unwrap();
        assert!(verify_journal_file(&file).is_err());
        drop(file);
        fs::remove_dir_all(root).unwrap();
    }
}
