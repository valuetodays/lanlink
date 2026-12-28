//! Foreground lifecycle and local control service.
use lanlink_core::logging::{Event, Level, LogConfig, Logger, Role};
use lanlink_network::discovery_session::DiscoverySession;
use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(any(test, lanlink_ci_poll_ms = "activity"))]
mod activity;
#[cfg(all(lanlink_ci_poll_ms = "activity", not(target_os = "linux")))]
compile_error!("the activity experiment requires Linux");
mod control;
mod desktop_link;
mod discovery;
mod discovery_config;
mod packet_state;
mod platform;
mod session;
#[cfg(test)]
mod snapshot_tests;
#[cfg(test)]
mod text_candidate;
#[cfg(any(test, target_os = "linux"))]
mod text_config;
pub mod text_delivery;

static STOP: AtomicBool = AtomicBool::new(false);

fn run_until(stop: &AtomicBool, mut poll: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    #[cfg(lanlink_ci_poll_ms = "activity")]
    let mut window = activity::Window::default();
    while !stop.load(Ordering::Relaxed) {
        poll()?;
        // The Linux comparison sets this cfg only on disposable CI binaries.
        #[cfg(lanlink_ci_poll_ms = "activity")]
        let interval = window.interval(Instant::now(), &activity::ACTIVITY);
        #[cfg(not(lanlink_ci_poll_ms = "activity"))]
        let interval = if cfg!(windows) || cfg!(lanlink_ci_poll_ms = "10") {
            10
        } else if cfg!(lanlink_ci_poll_ms = "20") {
            20
        } else {
            50
        };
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

enum RunFailure {
    Ownership,
    DiscoveryPort,
    DiscoveryRejected,
    Lifecycle,
}

impl From<io::Error> for RunFailure {
    fn from(_: io::Error) -> Self {
        Self::Lifecycle
    }
}

fn run_daemon(startup: discovery_config::Startup) -> Result<(), RunFailure> {
    let background = startup.background;
    let review = if startup.desktop {
        Some(desktop_link::receive()?)
    } else {
        None
    };
    let start = Instant::now();
    let logger = Logger::new(LogConfig::from_env()?, Role::Daemon)?;
    platform::prepare(background)?;
    let mut guard = match platform::Instance::acquire("v1") {
        Ok(guard) => guard,
        Err(error) => {
            record(&logger, "ownership_rejected", 1, start.elapsed())?;
            return Err(if error.kind() == io::ErrorKind::AddrInUse {
                RunFailure::Ownership
            } else {
                RunFailure::Lifecycle
            });
        }
    };
    // Do not bind before the authenticated local owner is acquired. A failed
    // explicit request never silently falls back to disabled discovery.
    let source = match startup.discovery {
        None => None,
        Some(config) => match config.bind(review.as_deref()) {
            Ok(source) => Some(source),
            Err(error) => {
                let (failure, event) = if error.kind() == io::ErrorKind::AddrInUse {
                    (RunFailure::DiscoveryPort, "discovery_port_occupied")
                } else {
                    (RunFailure::DiscoveryRejected, "discovery_start_rejected")
                };
                record(&logger, event, 1, start.elapsed())?;
                return Err(failure);
            }
        },
    };
    let mut discovery = discovery::DiscoveryOwner::<DiscoverySession>::new(source);
    record(&logger, "started", 0, start.elapsed())?;
    if !background {
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "READY")?;
        stdout.flush()?;
    }
    run_until(&STOP, || {
        if guard.poll_discovery(&mut discovery)? {
            if startup.desktop {
                // The Desktop may have exited. Its absence is not a stop request.
                let _ = writeln!(io::stdout().lock(), "REVOKED");
            }
            record(&logger, "discovery_revoked", 1, start.elapsed())?;
        }
        Ok(())
    })?;
    if discovery.stop().is_err() {
        record(&logger, "discovery_exit_failed", 1, start.elapsed())?;
    }
    drop(guard);
    record(&logger, "stopped", 0, start.elapsed())?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn run_text(config: text_config::TextCandidateConfig) -> io::Result<()> {
    let start = Instant::now();
    let logger = Logger::new(LogConfig::from_env()?, Role::Daemon)?;
    platform::prepare(false)?;
    let mut service = match packet_state::open_text(config) {
        Ok(service) => service,
        Err(error) => {
            record(&logger, "text_start_rejected", 1, start.elapsed())?;
            return Err(error);
        }
    };
    record(&logger, "started", 0, start.elapsed())?;
    {
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "READY")?;
        stdout.flush()?;
    }
    // READY only marks local readiness. Activation requires a confirmed
    // subscriber and a fresh owner poll. Revocation keeps local stop usable.
    run_until(&STOP, || {
        if service.poll()? {
            record(&logger, "text_revoked", 1, start.elapsed())?;
        }
        Ok(())
    })?;
    service.stop()?;
    record(&logger, "stopped", 0, start.elapsed())
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--help" {
        println!(
            "Usage: lanlink-daemon --foreground | --build-info\n\
             Offline packet state maintenance (daemon must be stopped):\n\
             --initialize-packet-state --confirm-new-namespace (first use only)\n\
             --check-packet-state (no append) | --reserve-packet-state (burns a range)\n\
             Never initialize after state loss; no network enabled by maintenance.\n\n\
             Explicit experimental discovery (foreground only):\n\
             lanlink-daemon --foreground --discover INDEX IPV4/PREFIX NAME HOST --ack-plaintext\n\
             NAME and HOST must be nonsecret aliases; discovery is unauthenticated plaintext.\n\
             Only enable on a network you are authorized to use. Default: disabled."
        );
        #[cfg(target_os = "linux")]
        println!(
            "Isolated plaintext text session (Linux foreground only):\n\
             --foreground --text INDEX IPV4/PREFIX NAME HOST --ack-plaintext\n\
             --confirm-isolated-network --confirm-no-legacy-identity\n\
             --peer IPV4:PORT NAME HOST [--peer IPV4:PORT NAME HOST ...]\n\
             Requires existing packet state, dedicated aliases and an explicit subscriber.\n\
             No authentication, delivery guarantee or automatic fallback."
        );
        return ExitCode::SUCCESS;
    }
    if args.len() == 1 && args[0] == "--build-info" {
        println!("{}", lanlink_core::build_info_for("lanlink-daemon"));
        return ExitCode::SUCCESS;
    }
    if let Some(action) = packet_state::Action::parse(&args) {
        return match packet_state::execute(action) {
            Ok(()) => {
                println!("Packet state maintenance completed; no network enabled.");
                ExitCode::SUCCESS
            }
            Err(_) => {
                eprintln!("Error: packet state maintenance rejected.");
                ExitCode::FAILURE
            }
        };
    }
    #[cfg(target_os = "linux")]
    if let Some(config) = text_config::TextCandidateConfig::foreground(&args) {
        return match run_text(config) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => {
                eprintln!("Error: foreground text startup or lifecycle failed.");
                ExitCode::FAILURE
            }
        };
    }
    let Some(startup) = discovery_config::Startup::parse(&args) else {
        eprintln!("Error: invalid daemon arguments. See --help.");
        return ExitCode::from(2);
    };
    let desktop = startup.desktop;
    match run_daemon(startup) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            if desktop {
                let status = match failure {
                    RunFailure::Ownership => "OCCUPIED",
                    RunFailure::DiscoveryPort => "PORT",
                    RunFailure::DiscoveryRejected => "REJECTED",
                    RunFailure::Lifecycle => "FAILED",
                };
                let _ = writeln!(io::stdout().lock(), "{status}");
            }
            let message = match failure {
                RunFailure::Ownership => "Error: daemon ownership unavailable.",
                RunFailure::DiscoveryPort => "Error: discovery UDP port unavailable.",
                RunFailure::DiscoveryRejected => "Error: discovery startup rejected.",
                RunFailure::Lifecycle => "Error: daemon startup or lifecycle failed.",
            };
            eprintln!("{message}");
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
