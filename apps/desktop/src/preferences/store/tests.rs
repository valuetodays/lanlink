use super::*;
use crate::preferences::tests::Sandbox;

#[test]
fn no_implicit_create_then_two_atomic_saves_and_a_restart() {
    let root = Sandbox::new();
    let dir = root.path();
    let mut doc = Document::load(&dir).unwrap();
    assert!(!dir.exists() && !doc.value.message_alerts);
    doc.value.message_alerts = true;
    let mut doc = doc.save(&dir).unwrap();
    assert!(Document::load(&dir).unwrap().value.message_alerts);
    doc.value.message_alerts = false;
    doc.save(&dir).unwrap();
    assert!(!Document::load(&dir).unwrap().value.message_alerts);
    assert_eq!(dir.read_dir().unwrap().count(), 1);
}

#[test]
fn failed_publish_preserves_previous_bytes_and_removes_only_own_temporary() {
    let root = Sandbox::new();
    let dir = root.path();
    let mut doc = Document::default().save(&dir).unwrap();
    let original = fs::read(dir.join(NAME)).unwrap();
    let stale = dir.join("settings-leftover.tmp");
    fs::write(&stale, b"stale").unwrap();
    doc.value.message_alerts = true;
    let result = doc.replace(&dir, |tmp, dest| {
        assert_eq!(fs::read(dest).unwrap(), original);
        assert!(Preferences::decode(&fs::read(tmp)?).unwrap().message_alerts);
        Err(io::ErrorKind::PermissionDenied.into())
    });
    assert!(matches!(result, Err(Failure::Access)));
    assert_eq!(fs::read(dir.join(NAME)).unwrap(), original);
    assert_eq!(fs::read(stale).unwrap(), b"stale");
    assert_eq!(dir.read_dir().unwrap().count(), 2);
}

#[test]
fn refuse_external_changes_removal_and_oversize() {
    let root = Sandbox::new();
    let dir = root.path();
    let doc = Document::default().save(&dir).unwrap();
    let path = dir.join(NAME);
    fs::write(&path, b"{}").unwrap();
    assert!(matches!(doc.clone().save(&dir), Err(Failure::Changed)));
    assert_eq!(fs::read(&path).unwrap(), b"{}");
    fs::write(&path, vec![b' '; LIMIT + 1]).unwrap();
    assert!(matches!(Document::load(&dir), Err(Failure::Invalid)));
    fs::remove_file(path).unwrap();
    assert!(matches!(doc.save(&dir), Err(Failure::Changed)));
}

#[test]
fn refuse_hard_links_and_directory_in_place_of_file() {
    let root = Sandbox::new();
    let dir = root.path();
    let doc = Document::default().save(&dir).unwrap();
    let file = dir.join(NAME);
    let other = dir.join("other");
    fs::hard_link(&file, &other).unwrap();
    assert!(matches!(Document::load(&dir), Err(Failure::Access)));
    assert!(matches!(doc.save(&dir), Err(Failure::Access)));
    fs::remove_file(&file).unwrap();
    fs::create_dir(file).unwrap();
    assert!(matches!(Document::load(&dir), Err(Failure::Access)));
    assert!(other.is_file());
}

#[cfg(target_os = "linux")]
#[test]
fn refuse_symlinks_and_loose_modes_without_chmod() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let root = Sandbox::new();
    let dir = root.path();
    Document::default().save(&dir).unwrap();
    let file = dir.join(NAME);
    let mode = |p: &Path| p.metadata().unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(&dir), mode(&file)), (0o700, 0o600));
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(matches!(Document::load(&dir), Err(Failure::Access)));
    assert_eq!(mode(&file), 0o644);
    let other = dir.join("other");
    fs::rename(&file, &other).unwrap();
    symlink(other, &file).unwrap();
    assert!(matches!(Document::load(&dir), Err(Failure::Access)));
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(Document::load(&dir), Err(Failure::Access)));
}

#[cfg(windows)]
#[test]
fn refuse_inherited_directory_without_rewriting_acl() {
    let root = Sandbox::new();
    let dir = root.path();
    fs::create_dir(&dir).unwrap();
    assert!(matches!(Document::load(&dir), Err(Failure::Access)));
    assert!(matches!(
        Document::default().save(&dir),
        Err(Failure::Access)
    ));
    assert_eq!(dir.read_dir().unwrap().count(), 0);
}
