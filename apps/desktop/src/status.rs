//! Read-only status query on the same authenticated IPC as CLI.
use crate::preferences::Output;
use lanlink_core::ipc::{CONNECT_BUDGET, ErrorCode, FRAME_BUDGET, State};
use lanlink_core::logging::{Event, Level};
use lanlink_ipc::Method;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::thread;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Idle,
    Checking,
    Stale,
    Running,
    Failed(ErrorCode),
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Not checked",
            Self::Checking => "Checking...",
            Self::Stale => "Connection changed. Refresh status.",
            Self::Running => "Daemon running (last check)",
            Self::Failed(ErrorCode::NotRunning) => "Daemon not running (last check)",
            Self::Failed(ErrorCode::AccessDenied) => "Access denied",
            Self::Failed(ErrorCode::Timeout) => "Connection timed out",
            Self::Failed(ErrorCode::InvalidFrame) => "Invalid IPC response",
            Self::Failed(ErrorCode::UnsupportedVersion) => "Unsupported IPC version",
            Self::Failed(_) => "Status unavailable",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Reading {
    pub status: Status,
    pub log_failed: bool,
}

fn read_status(output: &Output) -> Reading {
    let start = Instant::now();
    let id = format!("desktop-{}-status", std::process::id());
    let status = match lanlink_ipc::request_until(
        Method::Status,
        &id,
        start + CONNECT_BUDGET + FRAME_BUDGET,
    ) {
        Ok(State::Running) => Status::Running,
        Ok(State::Stopping) => Status::Failed(ErrorCode::InvalidFrame),
        Err(error) => Status::Failed(error),
    };
    // Logger creation and synchronous file IO stay off the UI thread.
    let log_failed = output
        .logger()
        .and_then(|logger| {
            logger.record(Event {
                level: if status == Status::Running {
                    Level::Info
                } else {
                    Level::Warn
                },
                component: "ipc",
                name: "status_checked",
                request_id: None,
                result: Some(if status == Status::Running { 0 } else { 1 }),
                elapsed: Some(start.elapsed()),
            })
        })
        .is_err();
    Reading { status, log_failed }
}

pub struct StatusPanel {
    output: Output,
    pub reading: Reading,
    pending: Option<Receiver<Reading>>,
}

impl Default for StatusPanel {
    fn default() -> Self {
        Self {
            output: Output::default(),
            reading: Reading {
                status: Status::Idle,
                log_failed: false,
            },
            pending: None,
        }
    }
}

impl StatusPanel {
    pub fn with_output(output: Output) -> Self {
        Self {
            output,
            ..Self::default()
        }
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn refresh(&mut self) -> bool {
        let output = self.output.clone();
        self.refresh_with(move || read_status(&output))
    }

    fn refresh_with(&mut self, query: impl FnOnce() -> Reading + Send + 'static) -> bool {
        if self.busy() {
            return false;
        }
        let (tx, rx) = sync_channel(1);
        match thread::Builder::new()
            .name("desktop-status".to_owned())
            .spawn(move || {
                let _ = tx.send(query());
            }) {
            Ok(_) => {
                self.reading.status = Status::Checking;
                self.pending = Some(rx);
                true
            }
            Err(_) => {
                self.reading.status = Status::Failed(ErrorCode::Internal);
                false
            }
        }
    }

    pub fn invalidate(&mut self) {
        // Only an explicit refresh can replace this state. Keep the slot
        // occupied until the previous worker has returned or disconnected.
        self.reading.status = Status::Stale;
    }

    pub fn poll(&mut self) {
        let Some(rx) = &self.pending else {
            return;
        };
        match rx.try_recv() {
            Ok(reading) => {
                if self.reading.status == Status::Stale {
                    self.reading.log_failed |= reading.log_failed;
                } else {
                    self.reading = reading;
                }
                self.pending = None;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                if self.reading.status != Status::Stale {
                    self.reading.status = Status::Failed(ErrorCode::Internal);
                }
                self.pending = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn finish(panel: &mut StatusPanel) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while panel.busy() {
            panel.poll();
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn one_in_flight_and_nonblocking_poll() {
        let mut panel = StatusPanel::default();
        let (release, wait) = sync_channel(1);
        assert!(panel.refresh_with(move || {
            wait.recv_timeout(Duration::from_secs(2)).unwrap();
            Reading {
                status: Status::Running,
                log_failed: false,
            }
        }));
        assert_eq!(panel.reading.status, Status::Checking);
        panel.poll();
        assert!(panel.busy());
        assert!(!panel.refresh_with(|| panic!("second query must not run")));
        release.send(()).unwrap();
        finish(&mut panel);
        assert_eq!(panel.reading.status, Status::Running);
        assert!(panel.refresh_with(|| Reading {
            status: Status::Failed(ErrorCode::Timeout),
            log_failed: true
        }));
        finish(&mut panel);
        assert_eq!(panel.reading.status, Status::Failed(ErrorCode::Timeout));
        assert!(panel.reading.log_failed);
    }

    #[test]
    fn disconnected_worker_clears_in_flight_and_does_not_claim_running() {
        let mut panel = StatusPanel::default();
        let (tx, rx) = sync_channel(1);
        panel.pending = Some(rx);
        drop(tx);
        panel.poll();
        assert!(!panel.busy());
        assert_eq!(panel.reading.status, Status::Failed(ErrorCode::Internal));
    }

    #[test]
    fn reconnect_discards_late_status_but_retains_logging_failure() {
        let mut panel = StatusPanel::default();
        panel.reading.status = Status::Failed(ErrorCode::NotRunning);
        panel.invalidate();
        assert_eq!(panel.reading.status, Status::Stale);
        let (tx, rx) = sync_channel(1);
        panel.pending = Some(rx);
        panel.reading.status = Status::Checking;
        panel.invalidate();
        panel.poll();
        assert!(panel.busy());
        assert!(!panel.refresh_with(|| panic!("overlapping status worker")));
        tx.send(Reading {
            status: Status::Running,
            log_failed: true,
        })
        .unwrap();
        panel.poll();
        assert_eq!(panel.reading.status, Status::Stale);
        assert!(panel.reading.log_failed && !panel.busy());
        assert!(panel.refresh_with(|| Reading {
            status: Status::Running,
            log_failed: false,
        }));
        finish(&mut panel);
        assert_eq!(panel.reading.status, Status::Running);
        assert!(!panel.reading.log_failed);
    }

    #[test]
    fn stale_worker_disconnect_cannot_replace_refresh_guidance() {
        let mut panel = StatusPanel::default();
        let (tx, rx) = sync_channel(1);
        panel.pending = Some(rx);
        panel.invalidate();
        panel.invalidate();
        drop(tx);
        panel.poll();
        assert!(!panel.busy());
        assert_eq!(panel.reading.status, Status::Stale);
    }

    #[test]
    fn expected_errors_distinct() {
        assert_ne!(
            Status::Failed(ErrorCode::NotRunning).label(),
            Status::Failed(ErrorCode::AccessDenied).label()
        );
        assert_ne!(
            Status::Failed(ErrorCode::Timeout).label(),
            Status::Running.label()
        );
    }
}
