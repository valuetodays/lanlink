use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "lanlink-cli-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("temporary directory");
        Self(path)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn isolated(temp: &Temp) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_lanlink"));
    command
        .env("LANLINK_LOG_DIR", &temp.0)
        .env("LANLINK_LOG_LEVEL", "INFO")
        .env_remove("LANLINK_LOG_MAX_FILE_BYTES")
        .env_remove("LANLINK_LOG_MAX_TOTAL_BYTES")
        .env_remove("LANLINK_LOG_RETENTION_DAYS");
    command
}

fn invoke(args: &[&str]) -> Output {
    let temp = Temp::new();
    isolated(&temp)
        .args(args)
        .output()
        .expect("launch LanLink test binary")
}

#[test]
fn help_aliases_are_equivalent() {
    let default_output = invoke(&[]);
    assert!(default_output.status.success());
    assert!(default_output.stderr.is_empty());
    let text = String::from_utf8(default_output.stdout.clone()).expect("UTF-8 help");
    assert!(text.contains("Usage: lanlink"));
    assert!(text.contains("/help"));
    assert!(text.contains("/version"));
    assert!(text.contains("not implemented yet"));

    for alias in ["help", "/help", "--help", "-h"] {
        let output = invoke(&[alias]);
        assert!(output.status.success());
        assert_eq!(output.stdout, default_output.stdout);
        assert!(output.stderr.is_empty());
    }
}

#[test]
fn version_aliases_use_workspace_version() {
    for alias in ["version", "/version", "--version", "-V"] {
        let output = invoke(&[alias]);
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).expect("UTF-8 version"),
            format!("lanlink {}\n", env!("CARGO_PKG_VERSION"))
        );
        assert!(output.stderr.is_empty());
    }
}

#[test]
fn unknown_command_fails_without_reflecting_input() {
    let output = invoke(&["invented-private-command"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let text = String::from_utf8(output.stderr).expect("UTF-8 error");
    assert!(text.contains("unsupported command"));
    assert!(!text.contains("invented-private-command"));
}

#[test]
fn unimplemented_send_does_not_report_success() {
    let output = invoke(&["/sendtext", "/to:example", "synthetic-private-message"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let text = String::from_utf8(output.stderr).expect("UTF-8 error");
    assert!(!text.contains("synthetic-private-message"));
}

#[test]
fn extra_arguments_are_rejected() {
    for command in ["/help", "/version"] {
        let output = invoke(&[command, "unexpected"]);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.is_empty());
    }
}

#[cfg(unix)]
#[test]
fn non_unicode_argument_is_rejected_without_panic() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let temp = Temp::new();
    let output = isolated(&temp)
        .arg(OsString::from_vec(vec![0xff]))
        .output()
        .expect("launch LanLink with non-Unicode input");
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
}

fn read_logs(temp: &Temp) -> String {
    let mut contents = String::new();
    for entry in fs::read_dir(&temp.0).expect("list logs") {
        let entry = entry.expect("directory entry");
        if entry.file_name().to_string_lossy().ends_with(".log") {
            contents.push_str(&fs::read_to_string(entry.path()).expect("read log"));
        }
    }
    contents
}

#[test]
fn concurrent_processes_share_logs_without_polluting_stdout() {
    let temp = Temp::new();
    let children: Vec<_> = (0..6)
        .map(|_| {
            isolated(&temp)
                .arg("/version")
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .expect("start CLI")
        })
        .collect();
    for child in children {
        let output = child.wait_with_output().expect("wait for CLI");
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).expect("UTF-8 output"),
            format!("lanlink {}\n", env!("CARGO_PKG_VERSION"))
        );
        assert!(output.stderr.is_empty());
    }
    let output = isolated(&temp)
        .args(["/sendtext", "synthetic-private-message"])
        .output()
        .expect("run CLI");
    assert_eq!(output.status.code(), Some(2));
    let logs = read_logs(&temp);
    assert_eq!(logs.lines().count(), 14);
    assert_eq!(logs.matches("event=started").count(), 7);
    assert_eq!(logs.matches("event=command_completed").count(), 6);
    assert_eq!(logs.matches("event=command_rejected").count(), 1);
    assert!(!logs.contains("synthetic-private-message"));
}

#[test]
fn log_initialization_failure_is_visible_and_off_is_supported() {
    let temp = Temp::new();
    let path = temp.0.join("file-instead-of-directory");
    fs::write(&path, "synthetic").expect("create file");
    let output = isolated(&temp)
        .env("LANLINK_LOG_DIR", &path)
        .arg("/version")
        .output()
        .expect("run CLI");
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let error = String::from_utf8(output.stderr).expect("UTF-8 error");
    assert!(error.contains("initialize file logging"));
    assert!(!error.contains("file-instead-of-directory"));
    let output = isolated(&temp)
        .env("LANLINK_LOG_DIR", &path)
        .env("LANLINK_LOG_LEVEL", "OFF")
        .arg("/version")
        .output()
        .expect("run CLI");
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
}
