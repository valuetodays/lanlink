//! Native snapshot validation in a separate test namespace and process.
use super::*;
use lanlink_core::ipc::subscription::{SubscribeOutcome, decode_ack};
use lanlink_core::ipc::users_snapshot::{UsersFrame, decode_frame};
use lanlink_core::ipc::{self, ErrorCode, Outcome, State};
use lanlink_core::peer_table::{MAX_PEERS, PeerPolicy, PeerTable};
use lanlink_ipc::test_fixture::{Connection, query};
use lanlink_ipc::users::QueryResult;
use std::io::{BufRead, BufReader};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};

struct Guard(Child);

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Guard {
    fn wait(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                assert!(status.success());
                return;
            }
            assert!(Instant::now() < deadline, "fixture did not stop");
            thread::sleep(Duration::from_millis(20));
        }
    }
}

fn fixture_table(total: usize) -> PeerTable {
    assert!(total <= MAX_PEERS);
    let mut table = PeerTable::new(PeerPolicy {
        capacity: MAX_PEERS,
        ..PeerPolicy::default()
    })
    .unwrap();
    let packet = format!("1:1:{}:{}:1:", "a".repeat(255), "b".repeat(255));
    for index in 0..total {
        table
            .observe(
                Duration::ZERO,
                1,
                SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), index as u16 + 1),
                packet.as_bytes(),
            )
            .unwrap();
    }
    table
}

#[test]
fn native_snapshot_child() {
    let Ok(namespace) = std::env::var("LANLINK_TEST_USERS_NAMESPACE") else {
        return;
    };
    assert!(
        namespace.starts_with("test-users-")
            && namespace.len() <= 48
            && namespace
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    );
    let total = std::env::var("LANLINK_TEST_USERS_COUNT")
        .unwrap()
        .parse()
        .unwrap();
    let mut instance = platform::Instance::acquire(&namespace).unwrap();
    instance.install_snapshot_fixture(fixture_table(total));
    println!("SNAPSHOT_READY");
    io::stdout().flush().unwrap();
    let mut active = false;
    let deadline = Instant::now() + Duration::from_secs(130);
    run_until(&STOP, || {
        assert!(Instant::now() < deadline, "fixture deadline");
        instance.poll()?;
        let current = instance.snapshot_active();
        if current != active {
            active = current;
            if active {
                println!("SNAPSHOT_ACTIVE");
            } else {
                println!("SNAPSHOT_IDLE");
            }
            io::stdout().flush()?;
        }
        Ok(())
    })
    .unwrap();
}

fn fixture(namespace: &str, count: usize) -> (Guard, Receiver<String>) {
    let mut child = Guard(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "snapshot_tests::native_snapshot_child",
                "--nocapture",
            ])
            .env("LANLINK_TEST_USERS_NAMESPACE", namespace)
            .env("LANLINK_TEST_USERS_COUNT", count.to_string())
            .env_remove("LANLINK_TEST_FIXTURE_EVENTS")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let stdout = child.0.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            for signal in ["SNAPSHOT_READY", "SNAPSHOT_ACTIVE", "SNAPSHOT_IDLE"] {
                if line.ends_with(signal) {
                    let _ = tx.send(signal.to_string());
                }
            }
        }
    });
    expect(&rx, "SNAPSHOT_READY");
    (child, rx)
}

fn expect(rx: &Receiver<String>, signal: &str) {
    assert_eq!(rx.recv_timeout(Duration::from_secs(25)).unwrap(), signal);
}

fn complete(namespace: &str, signals: &Receiver<String>, total: usize) -> u64 {
    let start = Instant::now();
    let QueryResult::Snapshot(snapshot) = query(namespace, "complete").unwrap() else {
        panic!("expected enabled snapshot");
    };
    let elapsed = start.elapsed();
    assert_eq!(snapshot.total(), total);
    for (index, row) in snapshot.rows().iter().enumerate() {
        assert_eq!(row.key.endpoint.port(), index as u16 + 1);
        assert_eq!(row.key.sender_name.as_slice(), &[b'a'; 255]);
        assert_eq!(row.key.sender_host.as_slice(), &[b'b'; 255]);
    }
    expect(signals, "SNAPSHOT_ACTIVE");
    expect(signals, "SNAPSHOT_IDLE");
    println!("[PASS] native snapshot rows={total} elapsed={elapsed:?}");
    snapshot.id()
}

fn control(namespace: &str, method: &str, state: State) {
    let mut conn = Connection::connect(namespace).unwrap();
    conn.send("control", method).unwrap();
    let response = conn.receive().unwrap();
    assert_eq!(
        ipc::decode_response(&response, "control").unwrap(),
        Outcome::Success(state)
    );
}

fn slow_reader(namespace: &str, signals: &Receiver<String>) -> Connection {
    let mut conn = Connection::connect(namespace).unwrap();
    conn.send("slow", "users").unwrap();
    let payload = conn.receive().unwrap();
    let UsersFrame::Page(page) = decode_frame(&payload, "slow").unwrap() else {
        panic!("missing first page");
    };
    assert_eq!(page.offset(), 0);
    assert_eq!(page.total(), MAX_PEERS);
    expect(signals, "SNAPSHOT_ACTIVE");
    conn
}

#[test]
#[ignore = "explicit native Release test harness CI gate"]
fn native_snapshot_process() {
    let prefix = format!("test-users-{}", std::process::id());
    let empty = format!("{prefix}-empty");
    let (mut child, signals) = fixture(&empty, 0);
    assert_eq!(complete(&empty, &signals, 0), 1);
    control(&empty, "stop", State::Stopping);
    child.wait();

    let full = format!("{prefix}-full");
    let (mut child, signals) = fixture(&full, MAX_PEERS);
    let first_id = complete(&full, &signals, MAX_PEERS);

    // Read the first actual frame and then stop consuming, leaving enough data
    // to exceed native pipe/socket buffers. No scheduler sleep guesses.
    let blocked = slow_reader(&full, &signals);
    assert_eq!(query(&full, "busy"), Err(ErrorCode::ResourceLimit));
    control(&full, "status", State::Running);
    let mut subscription = Connection::connect(&full).unwrap();
    subscription.send("sub", "subscribe").unwrap();
    assert!(matches!(
        decode_ack(&subscription.receive().unwrap(), "sub").unwrap(),
        SubscribeOutcome::Accepted(_)
    ));
    drop(blocked);
    expect(&signals, "SNAPSHOT_IDLE");
    println!("[PASS] slow reader busy/status/subscription and disconnect recovery");
    let recovered_id = complete(&full, &signals, MAX_PEERS);
    assert!(recovered_id > first_id);

    // Keep the client handle alive but do not read: the server must reclaim
    // the snapshot on its own remaining frame/absolute deadline.
    let stalled = slow_reader(&full, &signals);
    let start = Instant::now();
    expect(&signals, "SNAPSHOT_IDLE");
    println!(
        "[PASS] stalled reader lease released elapsed={:?}",
        start.elapsed()
    );
    let after_timeout = complete(&full, &signals, MAX_PEERS);
    assert!(after_timeout > recovered_id);
    drop(stalled);
    drop(subscription);

    // A pending snapshot cannot prevent Stop or retain the daemon's endpoint.
    let blocked = slow_reader(&full, &signals);
    control(&full, "stop", State::Stopping);
    child.wait();
    drop(blocked);
    assert!(matches!(
        Connection::connect(&full),
        Err(ErrorCode::NotRunning)
    ));
    println!("[PASS] stop during native snapshot");
}
