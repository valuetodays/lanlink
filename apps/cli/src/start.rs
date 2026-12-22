//! Same-user background launch; readiness is an authenticated status response.
use lanlink_core::ipc::{CONNECT_BUDGET, ErrorCode, FRAME_BUDGET, State};
use lanlink_ipc::Method;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

fn spawn() -> Result<Child, ErrorCode> {
    let exe = std::env::current_exe().map_err(|_| ErrorCode::Internal)?;
    let directory = exe.parent().ok_or(ErrorCode::Internal)?;
    let name = if cfg!(windows) {
        "lanlink-daemon.exe"
    } else {
        "lanlink-daemon"
    };
    // Never resolve through PATH or invoke a shell. The installed sibling
    // belongs to the same trust domain as this CLI.
    let mut command = Command::new(directory.join(name));
    command
        .arg("--background")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x00000008;
        command.creation_flags(DETACHED_PROCESS);
    }
    command.spawn().map_err(|_| ErrorCode::Internal)
}

fn ensure_running(
    mut request: impl FnMut(Method, Instant) -> Result<State, ErrorCode>,
    launch: impl FnOnce() -> Result<Child, ErrorCode>,
    budget: Duration,
) -> Result<&'static str, ErrorCode> {
    match request(
        Method::Status,
        Instant::now() + CONNECT_BUDGET + FRAME_BUDGET,
    ) {
        Ok(State::Running) => return Ok("running"),
        Err(ErrorCode::NotRunning) => {}
        Ok(State::Stopping) => return Err(ErrorCode::InvalidFrame),
        Err(error) => return Err(error),
    }
    let mut child = launch()?;
    let deadline = Instant::now() + budget;
    let outcome = loop {
        let now = Instant::now();
        if now >= deadline {
            break Err(ErrorCode::Timeout);
        }
        let exited = child.try_wait().map_err(|_| ErrorCode::Internal);
        let result = request(
            Method::Status,
            (now + Duration::from_millis(500)).min(deadline),
        );
        if Instant::now() >= deadline {
            break Err(ErrorCode::Timeout);
        }
        match result {
            Ok(State::Running) => break Ok("running"),
            Ok(State::Stopping) => break Err(ErrorCode::InvalidFrame),
            Err(ErrorCode::NotRunning | ErrorCode::Timeout | ErrorCode::InvalidFrame) => {}
            Err(error) => break Err(error),
        }
        // A competing launch may have won ownership. Continue bounded
        // probes even if this child exited; its exit never proves readiness.
        if let Err(error) = exited {
            break Err(error);
        }
        thread::sleep(
            deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(50)),
        );
    };
    if outcome.is_err() {
        // Cleanup only this invocation's direct child, not a PID obtained
        // from a file or a different daemon. Never send stop to an unknown owner.
        match child.try_wait() {
            Ok(Some(_)) => {
                if outcome == Err(ErrorCode::Timeout) {
                    return Err(ErrorCode::Internal);
                }
            }
            Ok(None) => {
                if child.kill().is_ok() {
                    let _ = child.wait();
                }
            }
            Err(_) => {}
        }
    }
    outcome
}

pub fn execute(
    request: impl FnMut(Method, Instant) -> Result<State, ErrorCode>,
    budget: Duration,
) -> Result<&'static str, ErrorCode> {
    ensure_running(request, spawn, budget)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_absence_permits_launch() {
        for (reply, expected) in [
            (Ok(State::Running), Ok("running")),
            (Ok(State::Stopping), Err(ErrorCode::InvalidFrame)),
            (Err(ErrorCode::AccessDenied), Err(ErrorCode::AccessDenied)),
            (Err(ErrorCode::Timeout), Err(ErrorCode::Timeout)),
            (Err(ErrorCode::InvalidFrame), Err(ErrorCode::InvalidFrame)),
            (
                Err(ErrorCode::UnsupportedVersion),
                Err(ErrorCode::UnsupportedVersion),
            ),
        ] {
            assert_eq!(
                ensure_running(
                    |method, _| {
                        assert_eq!(method, Method::Status);
                        reply
                    },
                    || panic!("must not launch"),
                    Duration::from_secs(1)
                ),
                expected
            );
        }
        assert_eq!(
            ensure_running(
                |_, _| Err(ErrorCode::NotRunning),
                || Err(ErrorCode::Internal),
                Duration::from_secs(1)
            ),
            Err(ErrorCode::Internal)
        );
    }
}
