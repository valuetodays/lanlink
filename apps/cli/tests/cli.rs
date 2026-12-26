mod common;

use common::{Running, Temp, invoke, isolated, output};
use std::fs;

#[test]
fn help_aliases_are_equivalent() {
    let default_output = invoke(&[]);
    assert!(default_output.status.success());
    assert!(default_output.stderr.is_empty());
    let text = String::from_utf8(default_output.stdout.clone()).expect("UTF-8 help");
    assert!(text.contains("Usage: lanlink"));
    assert!(text.contains("/help"));
    assert!(text.contains("/version"));
    assert!(text.contains("/buildinfo"));
    assert!(text.contains("/start"));
    assert!(text.contains("/status"));
    assert!(text.contains("/stop"));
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
fn build_info_is_compile_time_provenance() {
    let temp = Temp::new();
    for alias in ["buildinfo", "/buildinfo", "--build-info"] {
        let result = output(
            isolated(&temp)
                .env("LANLINK_BUILD_COMMIT", "runtime-not-build")
                .env("LANLINK_BUILD_TAG", "runtime-not-tag")
                .arg(alias),
        );
        assert!(result.status.success());
        assert!(result.stderr.is_empty());
        assert_eq!(
            String::from_utf8(result.stdout).expect("UTF-8 build info"),
            format!("{}\n", lanlink_core::build_info())
        );
    }
    let logs = read_logs(&temp);
    assert!(logs.contains(&format!("commit={}", lanlink_core::BUILD_COMMIT)));
    assert!(logs.contains(&format!("tag={}", lanlink_core::BUILD_TAG)));
    assert!(logs.contains(&format!("target={}", lanlink_core::BUILD_TARGET)));
    assert!(logs.contains(&format!("profile={}", lanlink_core::BUILD_PROFILE)));
    assert!(!logs.contains("runtime-not-build"));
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
fn ambiguous_recipient_and_argv_body_are_rejected() {
    let output = invoke(&["/sendtext", "/to:example", "synthetic-private-message"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let text = String::from_utf8(output.stderr).expect("UTF-8 error");
    assert!(!text.contains("synthetic-private-message"));
}

#[test]
fn extra_arguments_are_rejected() {
    for command in [
        "/help",
        "/version",
        "/buildinfo",
        "/start",
        "/status",
        "/stop",
    ] {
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
    let output = output(isolated(&temp).arg(OsString::from_vec(vec![0xff])));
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
        .map(|_| Running::start(isolated(&temp).arg("/version")).expect("start CLI"))
        .collect();
    for child in children {
        let output = child.finish().expect("wait for CLI");
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).expect("UTF-8 output"),
            format!("lanlink {}\n", env!("CARGO_PKG_VERSION"))
        );
        assert!(output.stderr.is_empty());
    }
    let output = output(isolated(&temp).args(["/sendtext", "synthetic-private-message"]));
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
    let result = output(
        isolated(&temp)
            .env("LANLINK_LOG_DIR", &path)
            .arg("/version"),
    );
    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty());
    let error = String::from_utf8(result.stderr).expect("UTF-8 error");
    assert!(error.contains("initialize file logging"));
    assert!(!error.contains("file-instead-of-directory"));
    let output = output(
        isolated(&temp)
            .env("LANLINK_LOG_DIR", &path)
            .env("LANLINK_LOG_LEVEL", "OFF")
            .arg("/version"),
    );
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
}

#[test]
fn bounded_process_rejects_stalled_child() {
    use std::process::Command;
    use std::time::Duration;

    const MARKER: &str = "LANLINK_TEST_STALLED_CHILD";
    if std::env::var_os(MARKER).is_some() {
        std::thread::sleep(Duration::from_secs(30));
        return;
    }
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--exact", "bounded_process_rejects_stalled_child"])
        .env(MARKER, "1");
    let error = Running::start(&mut command)
        .expect("spawn stalled child")
        .finish_with_timeout(Duration::from_millis(250))
        .expect_err("stalled child must time out");
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
}
