//! Queue order is confirmed at admission, independently of connection order.
use super::*;
use lanlink_core::ipc::users_snapshot::{UsersRead, UsersReader};
use std::collections::VecDeque;

struct Ticket {
    conn: Connection,
    id: String,
    sent: Instant,
}

fn submit(mut conn: Connection, rx: &Receiver<String>, depth: usize, tag: usize) -> Ticket {
    let id = format!("q{tag}");
    let sent = Instant::now();
    conn.send(&id, "users").unwrap();
    expect(rx, &format!("WAITING_{depth}"));
    Ticket { conn, id, sent }
}

fn fill(name: &str, rx: &Receiver<String>) -> VecDeque<Ticket> {
    let connect = |_| Connection::connect(name).unwrap();
    let clients: Vec<_> = (0..4).map(connect).collect();
    clients
        .into_iter()
        .rev()
        .enumerate()
        .map(|(index, conn)| submit(conn, rx, index + 1, index + 1))
        .collect()
}

fn memory(child: &Guard, stage: &str) {
    let path = format!("/proc/{}/status", child.0.id());
    let status = std::fs::read_to_string(path).unwrap();
    let kib = |key: &str| {
        let line = status.lines().find(|line| line.starts_with(key)).unwrap();
        let value = line.split_whitespace().nth(1).unwrap();
        value.parse::<u64>().unwrap()
    };
    let rss = kib("VmRSS:");
    let high = kib("VmHWM:");
    println!("E3c4 {stage} rss_kib={rss} high_kib={high}");
}

fn handoffs(name: &str, child: &Guard, rx: &Receiver<String>) {
    let held = slow_reader(name, rx);
    memory(child, "active");
    let mut queue = fill(name, rx);
    memory(child, "full");
    let busy = Instant::now();
    assert_eq!(query(name, "overflow"), Err(ErrorCode::ResourceLimit));
    println!("E3c4 busy_us={}", busy.elapsed().as_micros());
    let status = Instant::now();
    control(name, "status", State::Running);
    println!("E3c4 status_us={}", status.elapsed().as_micros());
    let cancel = Instant::now();
    drop(queue.pop_front().unwrap());
    expect(rx, "WAITING_3");
    println!("E3c4 cancel_us={}", cancel.elapsed().as_micros());
    queue.push_back(submit(Connection::connect(name).unwrap(), rx, 4, 5));
    drop(held);
    for (index, mut ticket) in queue.into_iter().enumerate() {
        expect(rx, &format!("WAITING_{}", 3 - index));
        let frame = ticket.conn.receive().unwrap();
        let UsersFrame::Page(page) = decode_frame(&frame, &ticket.id).unwrap() else {
            panic!("missing first page");
        };
        assert_eq!(page.id(), 2 + index as u64);
        assert_eq!((page.offset(), page.total()), (0, MAX_PEERS));
        let delay = ticket.sent.elapsed().as_micros();
        println!("E3c4 handoff={index} first_us={delay}");
    }
    expect(rx, "SNAPSHOT_IDLE");
}

fn full_transfer(name: &str, rx: &Receiver<String>, short: bool) {
    let held = slow_reader(name, rx);
    let mut queue = fill(name, rx);
    let mut first = queue.pop_front().unwrap();
    let mut reader = UsersReader::new(&first.id).unwrap();
    control(name, "status", State::Running);
    drop(held);
    expect(rx, "WAITING_3");
    let frame = first.conn.receive().unwrap();
    let start = Instant::now();
    let wait = start.duration_since(first.sent).as_micros();
    assert!(matches!(reader.push(&frame), Ok(UsersRead::Pending)));
    let expired = thread::spawn(move || {
        for mut ticket in queue {
            let result = ticket.conn.receive();
            let age = ticket.sent.elapsed();
            let us = age.as_micros();
            if short {
                let frame = decode_frame(&result.unwrap(), &ticket.id).unwrap();
                assert!(matches!(
                    frame,
                    UsersFrame::Failure(ErrorCode::ResourceLimit)
                ));
                assert!(age < ipc::FRAME_BUDGET);
                println!("E3c5 refused={} observed_us={us}", ticket.id);
            } else {
                assert_eq!(result.unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
                println!("E3c4 expired={} observed_us={us}", ticket.id);
            }
        }
    });
    for _ in 1..128 {
        let frame = first.conn.receive().unwrap();
        assert!(matches!(reader.push(&frame), Ok(UsersRead::Pending)));
    }
    let last = first.conn.receive().unwrap();
    let service = start.elapsed().as_micros();
    let UsersRead::Snapshot(snapshot) = reader.push(&last).unwrap() else {
        panic!("missing complete snapshot");
    };
    assert_eq!((snapshot.id(), snapshot.total()), (7, MAX_PEERS));
    for (index, row) in snapshot.rows().iter().enumerate() {
        assert_eq!(row.key.endpoint.port(), index as u16 + 1);
        assert_eq!(row.key.sender_name.as_slice(), &[b'a'; 255]);
        assert_eq!(row.key.sender_host.as_slice(), &[b'b'; 255]);
    }
    expired.join().unwrap();
    let mut depth = 3;
    while depth > 0 {
        let signal = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let count = signal.strip_prefix("WAITING_").unwrap();
        let next: usize = count.parse().unwrap();
        assert!(next < depth);
        depth = next;
    }
    expect(rx, "SNAPSHOT_IDLE");
    println!("short={short} rows=4096 pages=128 first_us={wait} service_us={service}");
}

fn pressure_case(policy: &str) {
    let name = format!("test-users-{}-pressure-{policy}", std::process::id());
    let (mut child, rx) = fixture(&name, MAX_PEERS);
    memory(&child, "ready");
    handoffs(&name, &child, &rx);
    full_transfer(&name, &rx, policy == "short");
    memory(&child, "idle");
    assert_eq!(complete(&name, &rx, MAX_PEERS), 8);
    let held = slow_reader(&name, &rx);
    let queue = fill(&name, &rx);
    let stop = Instant::now();
    control(&name, "stop", State::Stopping);
    child.wait();
    println!("E3c4 stop_exit_us={}", stop.elapsed().as_micros());
    drop((held, queue));
    assert!(matches!(
        Connection::connect(&name),
        Err(ErrorCode::NotRunning)
    ));
}

#[test]
#[ignore = "private Linux Release IPC pressure gate"]
fn native_fifo_pressure() {
    pressure_case("fifo");
    println!("[PASS] E3c4 native FIFO pressure");
}

#[test]
#[ignore = "private Linux Release IPC pressure gate"]
fn native_short_pressure() {
    pressure_case("short");
    println!("[PASS] E3c5 short");
}

#[test]
#[ignore = "private Linux Release IPC pressure gate"]
fn native_stock_pressure() {
    let name = format!("test-users-{}-pressure-stock", std::process::id());
    let (mut child, rx) = fixture(&name, MAX_PEERS);
    let held = slow_reader(&name, &rx);
    for index in 1..=4 {
        let sent = Instant::now();
        assert_eq!(query(&name, "stock"), Err(ErrorCode::ResourceLimit));
        let us = sent.elapsed().as_micros();
        println!("E3c5 stock={index} observed_us={us}");
    }
    control(&name, "status", State::Running);
    drop(held);
    expect(&rx, "SNAPSHOT_IDLE");
    assert_eq!(complete(&name, &rx, MAX_PEERS), 2);
    control(&name, "stop", State::Stopping);
    child.wait();
    println!("[PASS] E3c5 stock");
}
