//! User-only filesystem primitives. No packet state paths or initialization.
use super::native::packet_state;
use std::fs::File;
use std::io;
use std::path::Path;

fn check_parent(path: &Path) -> io::Result<()> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut components = path.components();
    if !path.is_absolute() || components.any(|p| p == std::path::Component::ParentDir) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    #[cfg(target_os = "windows")]
    packet_state::validate_parent(parent)?;
    #[cfg(target_os = "linux")]
    for ancestor in parent.ancestors() {
        if !ancestor.symlink_metadata()?.is_dir() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(())
}

/// Create a new directory under the caller's existing state directory.
pub fn create_directory(path: &Path) -> io::Result<()> {
    check_parent(path)?;
    #[cfg(target_os = "linux")]
    {
        packet_state::create_private(path, super::linux::effective_uid())
    }
    #[cfg(target_os = "windows")]
    {
        packet_state::create_private(path)
    }
}

/// Verify only. Never repair permissions or initialize missing state.
pub fn verify_directory(path: &Path) -> io::Result<()> {
    check_parent(path)?;
    #[cfg(target_os = "linux")]
    {
        super::linux::private_dir(path, super::linux::effective_uid())
    }
    #[cfg(target_os = "windows")]
    {
        packet_state::verify_private(path)
    }
}

/// Check the opened object, including link count and owner permissions.
pub fn verify_file(file: &File) -> io::Result<()> {
    packet_state::verify_journal_file(file)
}
