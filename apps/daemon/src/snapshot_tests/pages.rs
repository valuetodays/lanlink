//! Compare bounded writes on a fully consumed snapshot and a stalled reader.
use super::*;

fn usage(child: &Guard) -> (u64, u64, u64) {
    use std::fs;

    let root = format!("/proc/{}", child.0.id());
    let mut cpu = 0;
    let mut switches = 0;
    for task in fs::read_dir(format!("{root}/task")).unwrap() {
        let path = task.unwrap().path();
        let stat = fs::read_to_string(path.join("schedstat")).unwrap();
        let runtime = stat.split_whitespace().next().unwrap();
        cpu += runtime.parse::<u64>().unwrap();
        let status = fs::read_to_string(path.join("status")).unwrap();
        for line in status.lines() {
            if let Some((key, value)) = line.split_once(':')
                && key.ends_with("_ctxt_switches")
            {
                switches += value.trim().parse::<u64>().unwrap();
            }
        }
    }
    let status = fs::read_to_string(format!("{root}/status")).unwrap();
    let rss = status.lines().find(|s| s.starts_with("VmRSS:")).unwrap();
    let kib = rss.split_whitespace().nth(1).unwrap();
    (cpu, switches, kib.parse().unwrap())
}

fn sample(total: usize, pages: usize) {
    let pid = std::process::id();
    let name = format!("test-users-{pid}-{total}-pages-{pages}");
    let (mut child, rx) = fixture(&name, total);
    if total == MAX_PEERS {
        let held = slow_reader(&name, &rx);
        let start = Instant::now();
        for _ in 0..4 {
            assert_eq!(query(&name, "busy"), Err(ErrorCode::ResourceLimit));
        }
        let busy = start.elapsed().as_micros();
        control(&name, "status", State::Running);
        drop(held);
        expect(&rx, "SNAPSHOT_IDLE");
        println!("E4a slow pages={pages} refused=4 elapsed_us={busy}");
    }
    let id = 1 + u64::from(total == MAX_PEERS);
    let mut conn = Connection::connect(&name).unwrap();
    let before = usage(&child);
    let sent = Instant::now();
    conn.send("batch", "users").unwrap();
    let first = conn.receive().unwrap();
    let anchor = Instant::now();
    let reader = thread::spawn(move || arrival::collect(conn, &first, "batch", total, id));
    expect(&rx, "SNAPSHOT_ACTIVE");
    let probe = Instant::now();
    control(&name, "status", State::Running);
    let status = probe.elapsed().as_micros();
    let done = reader.join().unwrap().unwrap();
    expect(&rx, "SNAPSHOT_IDLE");
    let after = usage(&child);
    let first = anchor.duration_since(sent);
    let service = done.duration_since(anchor).as_micros();
    let elapsed = done.duration_since(sent);
    assert!(first < ipc::FRAME_BUDGET);
    assert!(elapsed < lanlink_ipc::users::QUERY_BUDGET);
    let first = first.as_micros();
    let elapsed = elapsed.as_micros();
    let cpu = after.0.checked_sub(before.0).unwrap();
    let switches = after.1.checked_sub(before.1).unwrap();
    let rss = after.2;
    let held = (total == MAX_PEERS).then(|| slow_reader(&name, &rx));
    let stop = Instant::now();
    control(&name, "stop", State::Stopping);
    let reply = stop.elapsed().as_micros();
    child.wait();
    let exit = stop.elapsed().as_micros();
    drop(held);
    assert!(matches!(
        Connection::connect(&name),
        Err(ErrorCode::NotRunning)
    ));
    println!(
        "E4a rows={total} pages={pages} first_us={first} service_us={service} total_us={elapsed} \
         status_us={status} stop_us={reply} exit_us={exit} cpu_ns={cpu} cs={switches} rss_kib={rss}"
    );
}

#[test]
#[ignore = "isolated Linux Release page batch comparison"]
fn native_pages() {
    let mut sizes = [32, 256, 512, 1024, MAX_PEERS];
    let mut limits = [1, 2];
    if std::env::var("GITHUB_EVENT_NAME").as_deref() == Ok("push") {
        sizes.reverse();
        limits.reverse();
    }
    for total in sizes {
        for pages in limits {
            sample(total, pages);
        }
    }
    println!("[PASS] E4a native total=10");
}
