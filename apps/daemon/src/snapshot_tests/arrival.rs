//! Short-wait admission across page boundaries, driven by native test clients.
use super::*;
use lanlink_core::ipc::users_snapshot::{UsersRead, UsersReader};

pub(super) fn collect(
    mut conn: Connection,
    first: &[u8],
    request: &str,
    total: usize,
    id: u64,
) -> Option<Instant> {
    let mut reader = UsersReader::new(request).unwrap();
    match reader.push(first).unwrap() {
        UsersRead::Failure(ErrorCode::ResourceLimit) if id == 2 => return None,
        UsersRead::Pending => {}
        _ => panic!("unexpected initial frame"),
    }
    for _ in 1..total.div_ceil(32) {
        let page = conn.receive().unwrap();
        assert!(matches!(reader.push(&page), Ok(UsersRead::Pending)));
    }
    let last = conn.receive().unwrap();
    let end = Instant::now();
    let UsersRead::Snapshot(snapshot) = reader.push(&last).unwrap() else {
        panic!("missing completed snapshot");
    };
    assert_eq!((snapshot.id(), snapshot.total()), (id, total));
    for (index, row) in snapshot.rows().iter().enumerate() {
        assert_eq!(row.key.endpoint.port(), index as u16 + 1);
        assert_eq!(row.key.sender_name.as_slice(), &[b'a'; 255]);
        assert_eq!(row.key.sender_host.as_slice(), &[b'b'; 255]);
    }
    Some(end)
}

fn sample(total: usize, lag: u64, trace: bool) -> bool {
    let pid = std::process::id();
    let prefix = match trace {
        true => "test-users-t",
        false => "test-users",
    };
    let name = format!("{prefix}-{pid}-{total}-{lag}-pressure-short");
    let (mut child, rx) = fixture(&name, total);
    let mut lead = Connection::connect(&name).unwrap();
    lead.send("lead", "users").unwrap();
    let first = lead.receive().unwrap();
    let anchor = Instant::now();
    let active = thread::spawn(move || collect(lead, &first, "lead", total, 1).unwrap());
    expect(&rx, "SNAPSHOT_ACTIVE");

    let mut next = Connection::connect(&name).unwrap();
    let target = anchor + Duration::from_millis(lag);
    thread::sleep(target.saturating_duration_since(Instant::now()));
    let sent = Instant::now();
    next.send("next", "users").unwrap();
    let follow = thread::spawn(move || {
        let frame = next.receive().unwrap();
        let reply = sent.elapsed();
        let end = collect(next, &frame, "next", total, 2);
        (reply, end)
    });
    expect(&rx, "WAITING_1");
    let probe = Instant::now();
    control(&name, "status", State::Running);
    let status = probe.elapsed();
    let lead_end = active.join().unwrap();
    let (reply, end) = follow.join().unwrap();
    assert!(reply < ipc::FRAME_BUDGET);
    expect(&rx, "WAITING_0");
    expect(&rx, "SNAPSHOT_IDLE");
    control(&name, "stop", State::Stopping);
    child.wait();
    assert!(matches!(
        Connection::connect(&name),
        Err(ErrorCode::NotRunning)
    ));

    if trace {
        let events = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(events.starts_with("TIMING "));
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_err());
        let offset = sent.duration_since(anchor).as_nanos();
        let received = offset + reply.as_nanos();
        let lead_done = lead_end.duration_since(anchor).as_nanos();
        let done = end.map_or(0, |time| time.duration_since(anchor).as_nanos());
        let probe_ns = status.as_nanos();
        println!(
            "E3c7 rows={total} lag={lag} sent={offset} recv={received} \
             lead={lead_done} done={done} status={probe_ns} {events}"
        );
        return end.is_some();
    }

    let offset = sent.duration_since(anchor).as_micros();
    let service = lead_end.duration_since(anchor).as_micros();
    let reply = reply.as_micros();
    let status = status.as_micros();
    let outcome = match end {
        Some(done) => format!("complete_us={}", done.duration_since(sent).as_micros()),
        None => String::from("busy"),
    };
    println!(
        "E3c6 rows={total} lag_ms={lag} offset_us={offset} service_us={service} \
         status_us={status} reply_us={reply} {outcome}"
    );
    end.is_some()
}

#[test]
#[ignore = "isolated Linux Release snapshot timing matrix"]
fn native_arrival() {
    let sizes = [256, 480, 512, 513, 640, 672, 673, 768];
    let mut cases: Vec<_> = sizes
        .into_iter()
        .flat_map(|rows| [(rows, 0), (rows, 250)])
        .collect();
    if std::env::var("GITHUB_EVENT_NAME").as_deref() == Ok("push") {
        cases.reverse();
    }
    let mut accepted = 0;
    for (rows, lag) in cases {
        if sample(rows, lag, false) {
            accepted += 1;
        }
    }
    assert!((1..16).contains(&accepted));
    println!("[PASS] E3c6 arrival accepted={accepted} total=16");
}

#[test]
#[ignore = "isolated Linux Release, verify each trace with timeline.py"]
fn native_timeline() {
    let mut cases = [480, 512, 513, 640, 672, 673];
    if std::env::var("GITHUB_EVENT_NAME").as_deref() == Ok("push") {
        cases.reverse();
    }
    for _ in 0..3 {
        for rows in cases {
            let lag = match rows {
                480 | 512 | 513 => 0,
                _ => 250,
            };
            sample(rows, lag, true);
        }
    }
    println!("[PASS] E3c7 native total=18");
}
