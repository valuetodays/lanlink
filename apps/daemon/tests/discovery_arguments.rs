//! Real binary negative startup paths: no interface selection or UDP bind.
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn malformed_opt_in_is_rejected_without_echo_or_ready() {
    const PRIVATE_MARKER: &str = "synthetic-private-marker";
    for args in [
        vec![
            "--foreground",
            "--discover",
            "0",
            "127.0.0.1/24",
            PRIVATE_MARKER,
            "lab-host",
        ],
        vec![
            "--foreground",
            "--discover",
            "0",
            "127.0.0.1/24",
            PRIVATE_MARKER,
            "lab-host",
            "--ack-plaintext",
        ],
        vec![
            "--background",
            "--discover",
            "0",
            "127.0.0.1/24",
            PRIVATE_MARKER,
            "lab-host",
            "--ack-plaintext",
        ],
    ] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_lanlink-daemon"))
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while child.try_wait().unwrap().is_none() {
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("invalid arguments did not exit");
            }
            thread::sleep(Duration::from_millis(10));
        }
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert_eq!(
            String::from_utf8_lossy(&output.stderr).trim(),
            "Error: invalid daemon arguments. See --help."
        );
    }
}
