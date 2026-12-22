use std::process::{Command, Output};

fn invoke(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lanlink"))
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

    let output = Command::new(env!("CARGO_BIN_EXE_lanlink"))
        .arg(OsString::from_vec(vec![0xff]))
        .output()
        .expect("launch LanLink with non-Unicode input");
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
}
