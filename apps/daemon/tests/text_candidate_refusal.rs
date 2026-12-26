#![cfg(any(target_os = "linux", target_os = "windows"))]

// Actual ordinary Daemon binary: these cases must stop at argument dispatch.
// No native socket, journal, or production Instance is needed by this fixture.
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const EXPLICIT: &[&str] = &[
    "--foreground",
    "--text-candidate",
    "12",
    "192.0.2.1/24",
    "dedicated-local",
    "local-host",
    "--ack-plaintext",
    "--confirm-isolated-network",
    "--confirm-no-legacy-identity",
    "--peer",
    "192.0.2.2:2425",
    "remote",
    "remote-host",
];

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let directory = std::env::temp_dir().join(format!(
            "lanlink-e3c-refusal-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&directory).unwrap();
        Self(directory)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Guard(Child);

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn invoke(args: &[&str]) -> (ExitStatus, String, String) {
    let fixture = Fixture::new();
    let log_dir = fixture.0.join("logs");
    let mut child = Guard(
        Command::new(env!("CARGO_BIN_EXE_lanlink-daemon"))
            .args(args)
            .env("LANLINK_LOG_DIR", &log_dir)
            .env("LANLINK_LOG_LEVEL", "INFO")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(status) = child.0.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < deadline, "candidate refusal did not exit");
        thread::sleep(Duration::from_millis(20));
    };
    let mut stdout = String::new();
    let mut stderr = String::new();
    child
        .0
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut stdout)
        .unwrap();
    child
        .0
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    assert!(!log_dir.exists(), "argument dispatch started logging");
    (status, stdout, stderr)
}

fn refused(args: &[&str]) {
    let (status, stdout, stderr) = invoke(args);
    assert_eq!(status.code(), Some(2));
    assert!(stdout.is_empty());
    assert_eq!(
        stderr.trim_end(),
        "Error: invalid daemon arguments. See --help."
    );
}

#[test]
fn complete_candidate_is_not_a_public_daemon_startup() {
    refused(EXPLICIT);
    let mut multiple = EXPLICIT.to_vec();
    multiple.extend(["--peer", "192.0.2.3:2425", "other", "other-host"]);
    refused(&multiple);
}

#[test]
fn incomplete_or_background_candidate_never_falls_back_to_discovery() {
    for position in [6, 7, 8, 9, 10, 11, 12] {
        let mut input = EXPLICIT.to_vec();
        input.remove(position);
        refused(&input);
    }
    let mut background = EXPLICIT.to_vec();
    background[0] = "--background";
    refused(&background);
    refused(&["--foreground", "--text-candidate"]);
    refused(&["--background", "--text-candidate"]);
}

#[test]
fn text_candidate_cannot_be_combined_with_legacy_or_maintenance_modes() {
    let mut legacy = EXPLICIT.to_vec();
    legacy[1] = "--discover";
    refused(&legacy);
    let mut maintenance = EXPLICIT.to_vec();
    maintenance.push("--initialize-packet-state");
    refused(&maintenance);
    let mut reserve = EXPLICIT.to_vec();
    reserve.push("--reserve-packet-state");
    refused(&reserve);
}

#[test]
fn public_help_does_not_advertise_unverified_candidate() {
    let (status, stdout, stderr) = invoke(&["--help"]);
    assert!(status.success());
    assert!(stderr.is_empty());
    assert!(stdout.contains("--foreground"));
    assert!(stdout.contains("--discover"));
    assert!(!stdout.contains("--text-candidate"));
    assert_eq!(
        stdout.contains("--foreground --text "),
        cfg!(target_os = "linux")
    );
    for flag in ["--confirm-isolated-network", "--confirm-no-legacy-identity"] {
        assert_eq!(stdout.contains(flag), cfg!(target_os = "linux"));
    }
}

#[test]
fn foreground_text_rejects_partial_authority_before_startup() {
    let mut full = EXPLICIT.to_vec();
    full[1] = "--text";
    #[cfg(target_os = "windows")]
    refused(&full);
    for position in [6, 7, 8, 9, 10, 11, 12] {
        let mut incomplete = full.clone();
        incomplete.remove(position);
        refused(&incomplete);
    }
    let mut duplicate = full.clone();
    duplicate.extend_from_slice(&full[9..]);
    refused(&duplicate);
    full[0] = "--background";
    refused(&full);
}
