use super::*;
use crate::preferences::tests::Sandbox;
use lanlink_core::logging::Event;
use std::fs;

fn settings(directory: &Path, level: LogLevel) -> Preferences {
    let raw = serde_json::json!({
        "version": 1,
        "log_directory": directory,
        "log_level": level,
    });
    Preferences::decode(&serde_json::to_vec(&raw).unwrap()).unwrap()
}

fn emit(output: &Output, fallback: &Path, level: bool, directory: bool) -> io::Result<()> {
    let config = LogConfig::new(fallback.to_owned());
    let logger = output.open(config, Overrides { level, directory })?;
    logger.record(Event {
        level: Level::Info,
        component: "ipc",
        name: "status_checked",
        request_id: None,
        result: Some(0),
        elapsed: None,
    })
}

fn written(path: &Path) -> bool {
    path.is_dir()
        && fs::read_dir(path).unwrap().any(|entry| {
            let path = entry.unwrap().path();
            path.extension().is_some_and(|ext| ext == "log")
                && fs::read_to_string(path).unwrap().contains("role=desktop")
        })
}

#[test]
fn workers_see_changes_and_off_never_creates_the_directory() {
    let root = Sandbox::new();
    let path = root.path();
    let fallback = path.with_file_name("default");
    let output = Output::default();
    let worker = output.clone();
    output.update(&settings(&path, LogLevel::Off));
    emit(&worker, &fallback, false, false).unwrap();
    assert!(!path.exists() && !fallback.exists());
    for level in [LogLevel::Warn, LogLevel::Error] {
        output.update(&settings(&path, level));
        emit(&worker, &fallback, false, false).unwrap();
        assert!(!written(&path));
    }
    private_fs::verify_directory(&path).unwrap();
    output.update(&settings(&path, LogLevel::Debug));
    emit(&worker, &fallback, false, false).unwrap();
    assert!(written(&path) && !fallback.exists());
    output.update(&Preferences::default());
    emit(&worker, &fallback, false, false).unwrap();
    assert!(written(&fallback));
}

#[test]
fn explicit_environment_overrides_each_field_independently() {
    let root = Sandbox::new();
    let path = root.path();
    let fallback = path.with_file_name("env");
    let output = Output::default();
    output.update(&settings(&path, LogLevel::Off));
    emit(&output, &fallback, false, true).unwrap();
    assert!(!path.exists() && !fallback.exists());
    emit(&output, &fallback, true, false).unwrap();
    assert!(written(&path) && !fallback.exists());
    output.update(&settings(&path, LogLevel::Trace));
    emit(&output, &fallback, false, true).unwrap();
    assert!(written(&fallback));
}

#[test]
fn file_in_place_of_directory_is_preserved_without_fallback() {
    let root = Sandbox::new();
    let path = root.path();
    let fallback = path.with_file_name("default");
    let output = Output::default();
    output.update(&settings(&path, LogLevel::Info));
    fs::write(&path, b"sentinel").unwrap();
    assert!(emit(&output, &fallback, false, false).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"sentinel");
    assert!(!fallback.exists());
    fs::remove_file(&path).unwrap();
    emit(&output, &fallback, false, false).unwrap();
    assert!(written(&path));
}

#[test]
fn untrusted_directory_is_rejected_without_repair() {
    let root = Sandbox::new();
    let path = root.path();
    fs::create_dir(&path).unwrap();
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert!(ensure_private(&path).is_err());
    assert!(private_fs::verify_directory(&path).is_err());
    assert!(fs::read_dir(&path).unwrap().next().is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn link_to_a_private_directory_is_rejected() {
    let root = Sandbox::new();
    let path = root.path();
    let link = path.with_file_name("other");
    private_fs::create_directory(&path).unwrap();
    std::os::unix::fs::symlink(&path, &link).unwrap();
    assert!(ensure_private(&link).is_err());
    assert!(ensure_private(&link.join("child")).is_err());
    assert!(fs::read_dir(&path).unwrap().next().is_none());
}
