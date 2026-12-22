#![cfg(any(target_os = "linux", target_os = "windows"))]

use lanlink_core::ipc::{ErrorCode, State};
use lanlink_ipc::{Method, request};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

struct Guard(Child);

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "requires a dedicated user without a running daemon; executed explicitly in CI"]
fn production_client_and_daemon() {
    assert_eq!(
        request(Method::Status, "before"),
        Err(ErrorCode::NotRunning)
    );
    let start = Instant::now();
    let mut child = Guard(
        Command::new(env!("CARGO_BIN_EXE_lanlink-daemon"))
            .arg("--foreground")
            .env("LANLINK_LOG_LEVEL", "OFF")
            .stdout(Stdio::piped())
            .stdin(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let stdout = child.0.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut line = String::new();
        if BufReader::new(stdout).read_line(&mut line).is_ok() {
            let _ = tx.send(line);
        }
    });
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(10)).unwrap().trim(),
        "READY"
    );
    assert_eq!(request(Method::Status, "status-1"), Ok(State::Running));
    assert_eq!(request(Method::Status, "status-2"), Ok(State::Running));
    assert!(child.0.try_wait().unwrap().is_none());
    assert_eq!(request(Method::Stop, "stop-1"), Ok(State::Stopping));
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = child.0.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        assert!(Instant::now() < deadline, "daemon did not exit");
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(request(Method::Status, "after"), Err(ErrorCode::NotRunning));
    println!(
        "P01.03B1 production client PASS elapsed={:?}",
        start.elapsed()
    );
}
