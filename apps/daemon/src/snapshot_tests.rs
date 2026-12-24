//! Native IPC in actual isolated test processes; no production enable switch.
use super::*;
use lanlink_core::ipc::{ErrorCode, State};
use lanlink_ipc::users::{QueryResult, query};
use lanlink_ipc::{Method, request};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl ChildGuard {
    fn wait(&mut self) -> std::process::ExitStatus {
        let deadline = Instant::now() + Duration::from_secs(25);
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < deadline, "snapshot fixture did not exit");
            thread::sleep(Duration::from_millis(20));
        }
    }
}

fn spawn(name: &str, key: &str, value: &str) -> (ChildGuard, Receiver<String>) {
    let mut guard = ChildGuard(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"])
            .env(key, value)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let output = guard.0.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            for signal in ["SNAPSHOT_READY", "SNAPSHOT_ACTIVE", "SNAPSHOT_IDLE"] {
                if line.ends_with(signal) {
                    let _ = tx.send(signal.to_string());
                }
            }
        }
    });
    (guard, rx)
}

fn expect_signal(rx: &Receiver<String>, signal: &str) {
    assert_eq!(rx.recv_timeout(Duration::from_secs(25)).unwrap(), signal);
}

#[test]
fn snapshot_daemon_fixture() {
    let Ok(count) = std::env::var("LANLINK_TEST_SNAPSHOT_ROWS") else {
        return;
    };
    let mut instance = platform::Instance::acquire("v1").unwrap();
    instance.install_snapshot_fixture(count.parse().unwrap());
    println!("SNAPSHOT_READY");
    io::stdout().flush().unwrap();
    let mut active = false;
    let deadline = Instant::now() + Duration::from_secs(90);
    run_until(&STOP, || {
        assert!(Instant::now() < deadline, "fixture budget expired");
        instance.poll()?;
        let current = instance.snapshot_active();
        if current != active {
            active = current;
            println!(
                "{}",
                if active { "SNAPSHOT_ACTIVE" } else { "SNAPSHOT_IDLE" }
            );
            io::stdout().flush()?;
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn snapshot_client_fixture() {
    if std::env::var_os("LANLINK_TEST_SNAPSHOT_CLIENT").is_none() {
        return;
    }
    assert!(matches!(query("abort"), Ok(QueryResult::Snapshot(_))));
}

fn assert_query(total: usize) {
    let start = Instant::now();
    let QueryResult::Snapshot(snapshot) = query("native-snapshot").unwrap() else {
        panic!("missing native snapshot");
    };
    assert_eq!(snapshot.total(), total);
    assert!(snapshot.rows().iter().all(|row| {
        row.key.sender_name.len() == 255 && row.key.sender_host.len() == 255
    }));
    println!(
        "[PASS] native users snapshot rows={total} elapsed={:?}",
        start.elapsed()
    );
}

#[test]
#[ignore = "dedicated user without daemon; explicit native IPC CI step"]
fn native_snapshot_process() {
    assert_eq!(
        request(Method::Status, "before"),
        Err(ErrorCode::NotRunning)
    );
    for count in [0, 4096] {
        let (mut daemon, signals) = spawn(
            "snapshot_tests::snapshot_daemon_fixture",
            "LANLINK_TEST_SNAPSHOT_ROWS",
            &count.to_string(),
        );
        expect_signal(&signals, "SNAPSHOT_READY");
        assert_query(count);
        expect_signal(&signals, "SNAPSHOT_ACTIVE");
        expect_signal(&signals, "SNAPSHOT_IDLE");
        if count != 0 {
            let (mut reader, _) = spawn(
                "snapshot_tests::snapshot_client_fixture",
                "LANLINK_TEST_SNAPSHOT_CLIENT",
                "1",
            );
            expect_signal(&signals, "SNAPSHOT_ACTIVE");
            assert_eq!(request(Method::Status, "during"), Ok(State::Running));
            reader.0.kill().unwrap();
            assert!(!reader.wait().success());
            expect_signal(&signals, "SNAPSHOT_IDLE");
            assert_query(count);
            expect_signal(&signals, "SNAPSHOT_ACTIVE");
            expect_signal(&signals, "SNAPSHOT_IDLE");
            println!("[PASS] native aborted snapshot lease reclaimed; status remained responsive");
        }
        assert_eq!(request(Method::Stop, "stop"), Ok(State::Stopping));
        assert!(daemon.wait().success());
    }
    assert_eq!(
        request(Method::Status, "after"),
        Err(ErrorCode::NotRunning)
    );
}
