//! Native snapshot validation in a separate test namespace and process.
use super::*;
use crate::discovery::{DiscoveryOwner, Source};
use lanlink_core::ipc::subscription::{SubscribeOutcome, decode_ack};
use lanlink_core::ipc::users_snapshot::{UsersFrame, decode_frame};
use lanlink_core::ipc::{self, ErrorCode, Outcome, State};
use lanlink_core::peer_table::{
    ChangeKind, MAX_PEERS, PeerChange, PeerPolicy, PeerState, PeerTable,
};
use lanlink_core::subscriptions::MAX_SUBSCRIPTIONS;
use lanlink_ipc::subscription::{ReceiveError, Subscription, SubscriptionEvent};
use lanlink_ipc::test_fixture::{Connection, query, subscribe};
use lanlink_ipc::users::QueryResult;
use std::cell::RefCell;
use std::io::{BufRead, BufReader};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};

#[cfg(target_os = "linux")]
mod arrival;
#[cfg(target_os = "linux")]
mod pages;
#[cfg(target_os = "linux")]
mod pressure;
#[cfg(target_os = "linux")]
pub(crate) mod timeline;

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
    if namespace.ends_with("-text-live") {
        assert_eq!(total, 0);
        println!("SNAPSHOT_READY");
        io::stdout().flush().unwrap();
        return text_delivery::service::run_fixture(instance, Vec::new).unwrap();
    }
    instance.install_snapshot_fixture(fixture_table(total));
    #[cfg(target_os = "linux")]
    if namespace.ends_with("-pages-1") || namespace.contains("-pressure-") {
        // Keep the original E3 pressure and deadline experiments at one page.
        instance.fixture_users().single_page = true;
    }
    #[cfg(target_os = "linux")]
    let short = namespace.ends_with("-pressure-short");
    #[cfg(target_os = "linux")]
    let queued = short || namespace.ends_with("-pressure-fifo");
    #[cfg(target_os = "linux")]
    if queued {
        instance.fixture_users().enable_fixture_queue(short);
    }
    #[cfg(target_os = "linux")]
    let mut depth = 0;
    #[cfg(target_os = "linux")]
    if namespace.starts_with("test-users-t-") {
        timeline::start();
    }
    println!("SNAPSHOT_READY");
    io::stdout().flush().unwrap();
    let mut active = false;
    let deadline = Instant::now() + Duration::from_secs(130);
    run_until(&STOP, || {
        assert!(Instant::now() < deadline, "fixture deadline");
        #[cfg(target_os = "linux")]
        timeline::at("tick", Instant::now());
        instance.poll()?;
        let current = instance.snapshot_active();
        #[cfg(target_os = "linux")]
        let current = if queued {
            let next = instance.fixture_users().fixture_depth();
            if depth != next {
                depth = next;
                println!("WAITING_{depth}");
                io::stdout().flush()?;
            }
            current || depth != 0
        } else {
            current
        };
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
    #[cfg(target_os = "linux")]
    timeline::finish();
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
            if line.starts_with("WAITING_") || line.starts_with("TIMING ") {
                let _ = tx.send(line.clone());
            }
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

// Only the test child can install or mutate this table. Commands are sent
// via its private stdin, not through the authenticated product IPC protocol.
const PRESSURE_BATCH: u16 = 32;
const PRESSURE_BATCHES: u16 = 16;

fn peer_step(table: &mut PeerTable, command: &str) -> Vec<PeerChange> {
    if let Some(raw) = command.strip_prefix("pressure-") {
        let batch: u16 = raw.parse().unwrap();
        assert!(batch < PRESSURE_BATCHES);
        let wire = format!("1:1:{}:{}:1:", "a".repeat(255), "b".repeat(255));
        let mut changes = Vec::new();
        for port in (batch * PRESSURE_BATCH + 1)..=((batch + 1) * PRESSURE_BATCH) {
            changes.extend(
                table
                    .observe(
                        Duration::ZERO,
                        1,
                        SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 3), port),
                        wire.as_bytes(),
                    )
                    .unwrap()
                    .changes,
            );
        }
        assert_eq!(changes.len(), usize::from(PRESSURE_BATCH));
        return changes;
    }
    let (time, packet, mode) = match command {
        "discover" => (0, 1, 1),
        "refresh" => (1, 2, 3),
        "update" => (2, 3, 0x0080_0004),
        "stale" => return table.advance(Duration::from_secs(12)).unwrap(),
        "reappear" => (13, 4, 1),
        "exit" => (14, 5, 2),
        "rediscover" => (16, 6, 1),
        "forget" => return table.forget_all(),
        "burst" => {
            // A bounded batch of 65 actual table transitions with no session
            // poll between them makes queue overflow deterministic.
            let mut changes = Vec::new();
            for port in 1..=65 {
                changes.extend(
                    table
                        .observe(
                            Duration::from_secs(15),
                            1,
                            SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 2), port),
                            b"1:1:burst:host:1:",
                        )
                        .unwrap()
                        .changes,
                );
            }
            return changes;
        }
        _ => panic!("unknown peer fixture command"),
    };
    let wire = format!("1:{packet}:user:host:{mode}:");
    table
        .observe(
            Duration::from_secs(time),
            1,
            SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 2425),
            wire.as_bytes(),
        )
        .unwrap()
        .changes
}

// No socket or real identity: the test drives the same DiscoveryOwner as
// production, with actual PeerTable transitions supplied by private stdin.
struct CommandSource {
    table: Option<PeerTable>,
    pending: Rc<RefCell<Option<String>>>,
}

impl Source for CommandSource {
    fn poll(&mut self, _: Duration) -> io::Result<Vec<PeerChange>> {
        let Some(command) = self.pending.borrow_mut().take() else {
            return Ok(Vec::new());
        };
        if command == "revoke" {
            return Err(io::Error::other("synthetic source failure"));
        }
        Ok(peer_step(self.table.as_mut().unwrap(), &command))
    }

    fn peers(&self) -> Option<&PeerTable> {
        self.table.as_ref()
    }

    fn stop(&mut self, _: Duration) -> io::Result<()> {
        self.table = None;
        Ok(())
    }

    fn abort(&mut self) {
        self.table = None;
    }
}

#[test]
fn native_peer_child() {
    let Ok(namespace) = std::env::var("LANLINK_TEST_PEER_NAMESPACE") else {
        return;
    };
    assert!(
        namespace.starts_with("test-peers-")
            && namespace.len() <= 48
            && namespace
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    );
    let mut instance = platform::Instance::acquire(&namespace).unwrap();
    let pending = Rc::new(RefCell::new(None));
    let mut discovery = DiscoveryOwner::new(Some(CommandSource {
        table: Some(
            PeerTable::new(PeerPolicy {
                stale_after: Duration::from_secs(10),
                ..PeerPolicy::default()
            })
            .unwrap(),
        ),
        pending: Rc::clone(&pending),
    }));
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    println!("PEER_READY");
    io::stdout().flush().unwrap();
    if namespace.ends_with("-text-pressure") {
        let mut number = 0;
        return text_delivery::service::run_fixture(instance, || {
            let count = match rx.try_recv() {
                Ok(command) if command == "burst" => TEXT_BATCH,
                Ok(command) if command == "witness" => 1,
                Err(mpsc::TryRecvError::Empty) => return Vec::new(),
                _ => panic!("invalid text fixture command or closed input"),
            };
            let batch = (0..count)
                .map(|_| {
                    number += 1;
                    pressure_event(number)
                })
                .collect();
            println!("PEER_DONE");
            io::stdout().flush().unwrap();
            batch
        })
        .unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(90);
    run_until(&STOP, || {
        assert!(Instant::now() < deadline, "peer fixture deadline");
        let command = match rx.try_recv() {
            Ok(command) => Some(command),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                return Err(io::Error::other("peer fixture stdin closed"));
            }
        };
        let expected_revoke = command.as_deref() == Some("revoke");
        let done = command.is_some();
        *pending.borrow_mut() = command;
        assert_eq!(instance.poll_discovery(&mut discovery)?, expected_revoke);
        if done {
            println!("PEER_DONE");
            io::stdout().flush()?;
        }
        Ok(())
    })
    .unwrap();
    discovery.stop().unwrap();
}

fn peer_fixture(namespace: &str) -> (Guard, Receiver<String>) {
    let mut child = Guard(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "snapshot_tests::native_peer_child",
                "--nocapture",
            ])
            .env("LANLINK_TEST_PEER_NAMESPACE", namespace)
            .env_remove("LANLINK_TEST_FIXTURE_EVENTS")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let stdout = child.0.stdout.take().unwrap();
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            for signal in ["PEER_READY", "PEER_DONE"] {
                if line.ends_with(signal) {
                    let _ = tx.send(signal.to_string());
                }
            }
        }
    });
    expect(&rx, "PEER_READY");
    (child, rx)
}

fn step(child: &mut Guard, signals: &Receiver<String>, command: &str) {
    let stdin = child.0.stdin.as_mut().unwrap();
    writeln!(stdin, "{command}").unwrap();
    stdin.flush().unwrap();
    expect(signals, "PEER_DONE");
}

fn next_peer(
    sub: &mut Subscription,
    kind: ChangeKind,
    event_id: &str,
) -> lanlink_core::peer_table::PeerKey {
    let SubscriptionEvent::Peer(event) = sub
        .receive_next(
            Some(Instant::now() + Duration::from_secs(5)),
            &AtomicBool::new(false),
        )
        .unwrap()
    else {
        panic!("expected peer event");
    };
    assert_eq!(event.event_id, event_id);
    assert_eq!(event.change.kind, kind);
    event.change.key
}

fn current_snapshot(namespace: &str) -> lanlink_core::peer_snapshot::PeerSnapshot {
    let QueryResult::Snapshot(snapshot) = query(namespace, "peer-view").unwrap() else {
        panic!("expected enabled snapshot");
    };
    snapshot
}

#[test]
fn native_discovery_source_revocation() {
    let namespace = format!("test-peers-{}-revoke", std::process::id());
    let (mut child, signals) = peer_fixture(&namespace);
    let stop = AtomicBool::new(false);
    let mut old = subscribe(&namespace, "old", &stop).unwrap();
    step(&mut child, &signals, "discover");
    let key = next_peer(&mut old, ChangeKind::Discovered, "e-1");
    assert_eq!(current_snapshot(&namespace).rows()[0].key, key);

    step(&mut child, &signals, "revoke");
    assert_eq!(
        old.receive_next(Some(Instant::now() + Duration::from_secs(5)), &stop),
        Err(ReceiveError::Disconnected)
    );
    control(&namespace, "status", State::Running);
    assert_eq!(query(&namespace, "disabled"), Ok(QueryResult::Disabled));
    let mut fresh = subscribe(&namespace, "fresh", &stop).unwrap();
    control(&namespace, "stop", State::Stopping);
    child.wait();
    assert_eq!(
        fresh.receive_next(Some(Instant::now() + Duration::from_secs(5)), &stop),
        Err(ReceiveError::Disconnected)
    );
    assert!(matches!(
        Connection::connect(&namespace),
        Err(ErrorCode::NotRunning)
    ));
}

#[test]
#[ignore = "explicit native Release test harness CI gate"]
fn native_peer_process() {
    let namespace = format!("test-peers-{}", std::process::id());
    let (mut child, signals) = peer_fixture(&namespace);
    let stop = AtomicBool::new(false);
    let start = Instant::now();
    let mut first = subscribe(&namespace, "first", &stop).unwrap();

    step(&mut child, &signals, "discover");
    let key = next_peer(&mut first, ChangeKind::Discovered, "e-1");
    let snapshot = current_snapshot(&namespace);
    assert_eq!(snapshot.total(), 1);
    assert_eq!(snapshot.rows()[0].key, key);
    assert_eq!(snapshot.rows()[0].peer.state, PeerState::Online);

    let mut late = subscribe(&namespace, "late", &stop).unwrap();
    step(&mut child, &signals, "refresh");
    step(&mut child, &signals, "update");
    for sub in [&mut first, &mut late] {
        assert_eq!(next_peer(sub, ChangeKind::Updated, "e-2"), key);
    }
    let snapshot = current_snapshot(&namespace);
    assert_eq!(snapshot.rows()[0].peer.options, 0x0080_0000);
    assert_eq!(snapshot.rows()[0].peer.last_packet, 3);

    for (command, kind, id, state) in [
        ("stale", ChangeKind::Stale, "e-3", PeerState::Stale),
        ("reappear", ChangeKind::Reappeared, "e-4", PeerState::Online),
        ("exit", ChangeKind::Offline, "e-5", PeerState::Offline),
    ] {
        step(&mut child, &signals, command);
        for sub in [&mut first, &mut late] {
            assert_eq!(next_peer(sub, kind, id), key);
        }
        let snapshot = current_snapshot(&namespace);
        assert_eq!(snapshot.rows()[0].key, key);
        assert_eq!(snapshot.rows()[0].peer.state, state);
    }
    step(&mut child, &signals, "forget");
    for sub in [&mut first, &mut late] {
        assert_eq!(next_peer(sub, ChangeKind::Forgotten, "e-6"), key);
    }
    assert_eq!(current_snapshot(&namespace).total(), 0);
    println!(
        "[PASS] native peer six transitions, quiet refresh, late subscription, snapshot consistency"
    );

    drop(late);
    step(&mut child, &signals, "burst");
    assert_eq!(
        first.receive_next(Some(Instant::now() + Duration::from_secs(5)), &stop),
        Err(ReceiveError::Protocol(ErrorCode::SubscriptionOverflow))
    );
    drop(first);
    control(&namespace, "status", State::Running);
    assert_eq!(current_snapshot(&namespace).total(), 65);
    let mut recovered = subscribe(&namespace, "recovered", &stop).unwrap();
    step(&mut child, &signals, "forget");
    // 65 forgotten events also overflow; recovery is explicit, not replay.
    assert_eq!(
        recovered.receive_next(Some(Instant::now() + Duration::from_secs(5)), &stop),
        Err(ReceiveError::Protocol(ErrorCode::SubscriptionOverflow))
    );
    drop(recovered);
    assert_eq!(current_snapshot(&namespace).total(), 0);
    let mut fresh = subscribe(&namespace, "fresh", &stop).unwrap();
    step(&mut child, &signals, "rediscover");
    assert_eq!(next_peer(&mut fresh, ChangeKind::Discovered, "e-137"), key);
    assert_eq!(current_snapshot(&namespace).total(), 1);
    control(&namespace, "stop", State::Stopping);
    child.wait();
    assert_eq!(
        fresh.receive_next(Some(Instant::now() + Duration::from_secs(5)), &stop),
        Err(ReceiveError::Disconnected)
    );
    assert!(matches!(
        Connection::connect(&namespace),
        Err(ErrorCode::NotRunning)
    ));
    println!(
        "[PASS] native peer overflow, resnapshot, reconnect and stop elapsed={:?}",
        start.elapsed()
    );
}

#[test]
#[ignore = "explicit native Release pressure CI gate"]
fn native_peer_pressure() {
    let namespace = format!("test-peers-{}-pressure", std::process::id());
    let (mut child, signals) = peer_fixture(&namespace);
    let stop = AtomicBool::new(false);
    let start = Instant::now();
    let mut fast = subscribe(&namespace, "fast", &stop).unwrap();
    let mut slow = subscribe(&namespace, "slow", &stop).unwrap();

    // The slow connection never reads an event during publication. The fast
    // reader consumes every batch before the next one is published. Thus no
    // individual batch exceeds the 64-frame Hub limit for a healthy reader.
    let total = PRESSURE_BATCH * PRESSURE_BATCHES;
    for batch in 0..PRESSURE_BATCHES {
        step(&mut child, &signals, &format!("pressure-{batch}"));
        for port in (batch * PRESSURE_BATCH + 1)..=((batch + 1) * PRESSURE_BATCH) {
            let key = next_peer(&mut fast, ChangeKind::Discovered, &format!("e-{port}"));
            assert_eq!(key.interface_scope, 1);
            assert_eq!(*key.endpoint.ip(), Ipv4Addr::new(192, 0, 2, 3));
            assert_eq!(key.endpoint.port(), port);
            assert_eq!(key.sender_name.as_slice(), &[b'a'; 255]);
            assert_eq!(key.sender_host.as_slice(), &[b'b'; 255]);
        }
        if batch % 4 == 3 {
            control(&namespace, "status", State::Running);
        }
        if batch + 1 == PRESSURE_BATCHES / 2 {
            assert_eq!(
                current_snapshot(&namespace).total(),
                usize::from((batch + 1) * PRESSURE_BATCH)
            );
        }
    }
    let snapshot = current_snapshot(&namespace);
    assert_eq!(snapshot.total(), usize::from(total));
    for (index, row) in snapshot.rows().iter().enumerate() {
        assert_eq!(row.key.endpoint.port(), index as u16 + 1);
        assert_eq!(row.peer.state, PeerState::Online);
        assert_eq!(row.key.sender_name.as_slice(), &[b'a'; 255]);
        assert_eq!(row.key.sender_host.as_slice(), &[b'b'; 255]);
    }
    println!(
        "[PASS] native fast subscriber received {total} ordered maximum-key events; status and snapshots elapsed={:?}",
        start.elapsed()
    );

    // Keep the old slow handle alive and unread while claiming every available
    // subscription. The 31st successful ACK proves the server no longer owns
    // the stalled subscription; the 32nd is still rejected.
    let mut others = Vec::new();
    for index in 0..(MAX_SUBSCRIPTIONS - 1) {
        others.push(subscribe(&namespace, &format!("capacity-{index}"), &stop).unwrap());
    }
    assert!(matches!(
        subscribe(&namespace, "excess", &stop),
        Err(ReceiveError::Protocol(ErrorCode::ResourceLimit))
    ));
    control(&namespace, "status", State::Running);
    println!(
        "[PASS] stalled subscription reclaimed before reader close; capacity={MAX_SUBSCRIPTIONS}"
    );

    // Depending on the native transport, a closed peer may leave a readable
    // prefix or discard it. Accept only an ordered strict prefix followed by
    // an explicit overflow or disconnect, never a silent gap or a timeout.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut prefix = 0;
    let terminal = loop {
        match slow.receive_next(Some(deadline), &stop) {
            Ok(SubscriptionEvent::Peer(event)) => {
                prefix += 1;
                assert!(prefix < total);
                assert_eq!(event.event_id, format!("e-{prefix}"));
                assert_eq!(event.change.kind, ChangeKind::Discovered);
                assert_eq!(event.change.key.endpoint.port(), prefix);
            }
            Err(error) => {
                assert!(matches!(
                    error,
                    ReceiveError::Disconnected
                        | ReceiveError::Protocol(ErrorCode::SubscriptionOverflow)
                ));
                break error;
            }
            other => panic!("unexpected stalled subscriber outcome: {other:?}"),
        }
    };
    println!("[PASS] stalled reader terminal={terminal:?} buffered_prefix={prefix}/{total}");
    drop(slow);

    drop(others);
    control(&namespace, "status", State::Running);
    let mut recovered = subscribe(&namespace, "recovered-pressure", &stop).unwrap();
    step(&mut child, &signals, "discover");
    let next_id = format!("e-{}", total + 1);
    let key = next_peer(&mut fast, ChangeKind::Discovered, &next_id);
    assert_eq!(
        next_peer(&mut recovered, ChangeKind::Discovered, &next_id),
        key
    );
    assert_eq!(current_snapshot(&namespace).total(), usize::from(total) + 1);
    control(&namespace, "stop", State::Stopping);
    child.wait();
    assert_eq!(
        recovered.receive_next(Some(Instant::now() + Duration::from_secs(5)), &stop),
        Err(ReceiveError::Disconnected)
    );
    assert!(matches!(
        Connection::connect(&namespace),
        Err(ErrorCode::NotRunning)
    ));
    println!(
        "[PASS] native pressure reconnect, fresh event, snapshot and stop elapsed={:?}",
        start.elapsed()
    );
}

#[test]
fn native_disabled_text_process_denies_even_a_visible_peer() {
    use lanlink_core::ipc::text::{TextAvailability, TextSendRequest};
    use lanlink_core::ipmsg_text::TextEncoding;
    use lanlink_ipc::test_fixture::{text_candidate, text_send, text_status, text_subscribe};

    let namespace = format!("test-users-{}-text", std::process::id());
    let (mut child, _signals) = fixture(&namespace, 1);
    assert_eq!(
        text_status(&namespace, "before"),
        Ok(TextAvailability::Disabled)
    );
    let QueryResult::Snapshot(snapshot) = query(&namespace, "visible").unwrap() else {
        panic!("expected a visible peer");
    };
    assert_eq!(snapshot.total(), 1);
    assert_eq!(
        text_candidate(&namespace, "candidate"),
        Err(ErrorCode::AccessDenied)
    );
    let send = TextSendRequest {
        session: 7,
        peer: snapshot.rows()[0].key.clone(),
        encoding: TextEncoding::Utf8,
        body: "synthetic".into(),
        request_ack: true,
    };
    assert_eq!(
        text_send(&namespace, "attempt", send),
        Err(ErrorCode::AccessDenied)
    );
    let stop = AtomicBool::new(false);
    assert!(matches!(
        text_subscribe(&namespace, "subscribe", 7, &stop),
        Err(ReceiveError::Protocol(ErrorCode::AccessDenied))
    ));
    assert_eq!(
        text_status(&namespace, "after"),
        Ok(TextAvailability::Disabled)
    );
    control(&namespace, "status", State::Running);
    control(&namespace, "stop", State::Stopping);
    child.wait();
}

#[test]
fn native_text_process_handshake_event_and_last_disconnect() {
    use lanlink_core::ipc::text::TextAvailability::{Active, Closed, Pending};
    use lanlink_core::ipc::text::events::TextEventData;
    use lanlink_core::text_send::SendStatus;
    use lanlink_ipc::test_fixture::{text_candidate, text_status, text_subscribe};

    let namespace = format!("test-users-{}-text-live", std::process::id());
    let (mut child, _signals) = fixture(&namespace, 0);
    let stop = AtomicBool::new(false);
    assert_eq!(text_status(&namespace, "before"), Ok(Pending));
    assert_eq!(text_candidate(&namespace, "candidate"), Ok(7));
    assert!(matches!(
        text_subscribe(&namespace, "stale", 8, &stop),
        Err(ReceiveError::Protocol(ErrorCode::AccessDenied))
    ));
    assert_eq!(text_candidate(&namespace, "retry"), Ok(7));

    let mut first = text_subscribe(&namespace, "first", 7, &stop).unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    let event = first.receive_next(Some(end), &stop).unwrap();
    let TextEventData::SendStatus(terminal) = event.data else {
        panic!("missing synthetic terminal event");
    };
    assert_eq!(terminal.id.session, 7);
    assert_eq!(terminal.id.sequence, 1);
    assert_eq!(terminal.status, SendStatus::AckMatched);
    assert_eq!(text_status(&namespace, "live"), Ok(Active(7)));

    let second = text_subscribe(&namespace, "second", 7, &stop).unwrap();
    assert_ne!(first.subscription_id(), second.subscription_id());
    drop(first);
    control(&namespace, "status", State::Running);
    assert_eq!(text_status(&namespace, "remaining"), Ok(Active(7)));
    drop(second);
    let end = Instant::now() + Duration::from_secs(5);
    while text_status(&namespace, "ended").unwrap() != Closed {
        assert!(Instant::now() < end, "last subscription was not reclaimed");
        thread::sleep(Duration::from_millis(20));
    }
    assert!(matches!(
        text_subscribe(&namespace, "replay", 7, &stop),
        Err(ReceiveError::Protocol(ErrorCode::AccessDenied))
    ));
    control(&namespace, "status", State::Running);
    control(&namespace, "stop", State::Stopping);
    child.wait();
}

const TEXT_BATCH: u32 = 32;

fn pressure_event(packet_number: u32) -> lanlink_core::ipc::text::events::TextEventData {
    use lanlink_core::ipc::text::events::{TextEventData, TextReceivedEvent};
    use lanlink_core::ipmsg_text::TextEncoding;
    use lanlink_core::peer_table::PeerKey;

    TextEventData::Received(TextReceivedEvent {
        session: 7,
        peer: PeerKey {
            interface_scope: 1,
            endpoint: "192.0.2.2:2425".parse().unwrap(),
            sender_name: b"allowed".to_vec(),
            sender_host: b"host".to_vec(),
        },
        packet_number,
        encoding: TextEncoding::Ascii,
        body: "\t".repeat(8000),
        request_ack: false,
    })
}

#[test]
fn native_text_pressure_reclaims_only_the_unread_stream() {
    use lanlink_core::ipc::text::TextAvailability;
    use lanlink_core::ipc::text::events::{TextEvent, TextEventData};
    use lanlink_ipc::test_fixture::{text_status, text_subscribe};

    let namespace = format!("test-peers-{}-text-pressure", std::process::id());
    let (mut child, signals) = peer_fixture(&namespace);
    let stop = AtomicBool::new(false);
    let deadline = || Some(Instant::now() + Duration::from_secs(5));
    let mut fast = text_subscribe(&namespace, "fast", 7, &stop).unwrap();
    let first = fast.receive_next(deadline(), &stop).unwrap();
    assert!(matches!(first.data, TextEventData::SendStatus(_)));
    assert_eq!(first.event_id, "e-1");
    let mut slow = text_subscribe(&namespace, "slow", 7, &stop).unwrap();
    control(&namespace, "status", State::Running);

    let verify = |event: TextEvent, number| {
        assert_eq!(event.event_id, format!("e-{}", number + 1));
        assert!(event.data == pressure_event(number));
    };
    // Only advance after the fast reader has consumed the entire prior batch.
    // The second client keeps its handle open without reading any events.
    let total = 4 * TEXT_BATCH;
    for batch in 0..4 {
        step(&mut child, &signals, "burst");
        for offset in 1..=TEXT_BATCH {
            let event = fast.receive_next(deadline(), &stop).unwrap();
            verify(event, batch * TEXT_BATCH + offset);
        }
        assert_eq!(
            text_status(&namespace, "state"),
            Ok(TextAvailability::Active(7))
        );
    }

    // Fill every remaining shared slot before touching the stalled handle.
    let mut others = Vec::new();
    for index in 1..MAX_SUBSCRIPTIONS {
        let id = format!("other-{index}");
        others.push(text_subscribe(&namespace, &id, 7, &stop).unwrap());
    }
    assert!(matches!(
        text_subscribe(&namespace, "excess", 7, &stop),
        Err(ReceiveError::Protocol(ErrorCode::ResourceLimit))
    ));
    control(&namespace, "status", State::Running);

    let end = deadline();
    let mut prefix = 0;
    loop {
        match slow.receive_next(end, &stop) {
            Ok(event) => {
                prefix += 1;
                assert!(prefix < total);
                verify(event, prefix);
            }
            Err(ReceiveError::Disconnected) => break,
            Err(error) => panic!("unexpected slow text reader result: {error:?}"),
        }
    }
    let mut late = others.pop().unwrap();
    drop(others);
    control(&namespace, "status", State::Running);
    step(&mut child, &signals, "witness");
    verify(fast.receive_next(deadline(), &stop).unwrap(), total + 1);
    verify(late.receive_next(deadline(), &stop).unwrap(), total + 1);
    control(&namespace, "stop", State::Stopping);
    child.wait();
}
