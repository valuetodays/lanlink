//! Foreground lifecycle and local control service.
use lanlink_core::logging::{Event, Level, LogConfig, Logger, Role};
use lanlink_network::discovery_session::DiscoverySession;
use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

mod control;
mod discovery;
mod platform;
mod session;
#[cfg(test)]
mod snapshot_tests;

static STOP: AtomicBool = AtomicBool::new(false);

fn run_until(stop: &AtomicBool, mut poll: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    while !stop.load(Ordering::Relaxed) {
        poll()?;
        let interval = if cfg!(windows) { 10 } else { 50 };
        thread::sleep(Duration::from_millis(interval));
    }
    Ok(())
}

fn record(logger: &Logger, name: &'static str, result: u8, elapsed: Duration) -> io::Result<()> {
    logger.record(Event {
        level: if result == 0 {
            Level::Info
        } else {
            Level::Error
        },
        component: "lifecycle",
        name,
        request_id: None,
        result: Some(result),
        elapsed: Some(elapsed),
    })
}

fn run_daemon(background: bool) -> io::Result<()> {
    let start = Instant::now();
    let logger = Logger::new(LogConfig::from_env()?, Role::Daemon)?;
    platform::prepare(background)?;
    let mut guard = match platform::Instance::acquire("v1") {
        Ok(guard) => guard,
        Err(error) => {
            record(&logger, "ownership_rejected", 1, start.elapsed())?;
            return Err(error);
        }
    };
    record(&logger, "started", 0, start.elapsed())?;
    if !background {
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "READY")?;
        stdout.flush()?;
    }
    // D3 will supply an explicitly authorized bound source only after owner
    // acquisition. Until configuration review, no network is opened.
    let mut discovery = discovery::DiscoveryOwner::<DiscoverySession>::new(None);
    run_until(&STOP, || {
        if guard.poll_discovery(&mut discovery)? {
            record(&logger, "discovery_revoked", 1, start.elapsed())?;
        }
        Ok(())
    })?;
    if discovery.stop().is_err() {
        record(&logger, "discovery_exit_failed", 1, start.elapsed())?;
    }
    drop(guard);
    record(&logger, "stopped", 0, start.elapsed())
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--help" {
        println!("Usage: lanlink-daemon --foreground | --build-info");
        return ExitCode::SUCCESS;
    }
    if args.len() == 1 && args[0] == "--build-info" {
        println!("{}", lanlink_core::build_info_for("lanlink-daemon"));
        return ExitCode::SUCCESS;
    }
    if args.len() != 1 || (args[0] != "--foreground" && args[0] != "--background") {
        eprintln!("Error: expected --foreground, --build-info or --help.");
        return ExitCode::from(2);
    }
    match run_daemon(args[0] == "--background") {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            if error.kind() == io::ErrorKind::AddrInUse {
                eprintln!("Error: daemon ownership unavailable.");
            } else {
                eprintln!("Error: daemon startup or lifecycle failed.");
            }
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc;

    // A separate unit-test process exercises the real OS ownership primitive
    // in an isolated namespace, without occupying a user's production endpoint.
    #[test]
    fn instance_child_fixture() {
        let Ok(name) = std::env::var("LANLINK_TEST_INSTANCE") else {
            return;
        };
        let guard = platform::Instance::acquire(&name).unwrap();
        println!("FIXTURE_READY");
        io::stdout().flush().unwrap();
        let mut command = String::new();
        io::stdin().read_line(&mut command).unwrap();
        assert_eq!(command.trim(), "stop");
        drop(guard);
    }

    struct ChildGuard(Child);

    impl Drop for ChildGuard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn spawn_fixture(name: &str) -> (ChildGuard, mpsc::Receiver<()>) {
        use std::io::{BufRead, BufReader};
        let mut child = ChildGuard(
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "tests::instance_child_fixture", "--nocapture"])
                .env("LANLINK_TEST_INSTANCE", name)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let stdout = child.0.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if line.ends_with("FIXTURE_READY") {
                    let _ = tx.send(());
                }
            }
        });
        (child, rx)
    }

    fn wait(child: &mut ChildGuard) -> std::process::ExitStatus {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = child.0.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < deadline, "fixture did not exit");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn competing_process_and_recovery() {
        let name = format!("test-{}", std::process::id());
        let (mut first, ready) = spawn_fixture(&name);
        ready.recv_timeout(Duration::from_secs(10)).unwrap();
        let (mut second, _) = spawn_fixture(&name);
        assert!(!wait(&mut second).success());
        assert!(first.0.try_wait().unwrap().is_none());

        first.0.kill().unwrap();
        wait(&mut first);
        let (mut recovered, ready) = spawn_fixture(&name);
        ready.recv_timeout(Duration::from_secs(10)).unwrap();
        recovered
            .0
            .stdin
            .take()
            .unwrap()
            .write_all(b"stop\n")
            .unwrap();
        assert!(wait(&mut recovered).success());
        let guard = platform::Instance::acquire(&name).unwrap();
        drop(guard);
    }

    #[test]
    fn cancellation_returns() {
        let stop = AtomicBool::new(false);
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(20));
                stop.store(true, Ordering::Relaxed);
            });
            run_until(&stop, || Ok(())).unwrap();
        });
    }
}
