//! Read-only, user-invoked status dialogs. Background polling never opens one.
use crate::status::{Reading, Status};
use eframe::egui;
use lanlink_core::ipc::ErrorCode;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Severity {
    Info,
    Warning,
    Error,
}

impl Severity {
    fn label(self) -> &'static str {
        match self {
            Self::Info => "Information",
            Self::Warning => "Warning",
            Self::Error => "Error",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Notice {
    severity: Severity,
    status: &'static str,
    guidance: &'static str,
    log_failed: bool,
}

impl Notice {
    fn from_reading(reading: Reading) -> Self {
        let (severity, guidance) = match reading.status {
            Status::Idle => (Severity::Info, "Refresh status to check the local Daemon."),
            Status::Checking => (Severity::Info, "Waiting for the current status check."),
            Status::Running => (
                Severity::Info,
                "The last status check succeeded. This is not a LAN connectivity test.",
            ),
            Status::Failed(ErrorCode::NotRunning) => (
                Severity::Warning,
                "Start the local Daemon separately, then refresh status.",
            ),
            Status::Failed(ErrorCode::AccessDenied) => (
                Severity::Error,
                "Check the local account and IPC permissions. No permissions were changed.",
            ),
            Status::Failed(ErrorCode::Timeout) => (
                Severity::Error,
                "The status request timed out. Refresh status to retry.",
            ),
            Status::Failed(ErrorCode::UnsupportedVersion) => (
                Severity::Error,
                "Check that Desktop and Daemon use compatible product versions.",
            ),
            Status::Failed(_) => (
                Severity::Error,
                "The status check failed. Refresh status to retry.",
            ),
        };
        Self {
            severity: if reading.log_failed && severity == Severity::Info {
                Severity::Warning
            } else {
                severity
            },
            status: reading.status.label(),
            guidance,
            log_failed: reading.log_failed,
        }
    }
}

#[derive(Default)]
pub struct StatusDialog {
    open: bool,
}

impl StatusDialog {
    pub fn open(&mut self) {
        self.open = true;
    }

    pub fn draw(&mut self, ctx: &egui::Context, reading: Reading) {
        if !self.open {
            return;
        }
        let notice = Notice::from_reading(reading);
        let result = egui::Modal::new(egui::Id::new("status_notice")).show(ctx, |ui| {
            ui.set_max_width(360.0);
            ui.heading("Daemon status");
            ui.label(notice.severity.label());
            ui.separator();
            ui.label(notice.status);
            ui.label(notice.guidance);
            if notice.log_failed {
                ui.label("File logging unavailable.");
            }
            ui.separator();
            ui.button("OK").clicked()
        });
        if result.inner || result.should_close() {
            self.open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(status: Status, log_failed: bool) -> Reading {
        Reading { status, log_failed }
    }

    #[test]
    fn severity_distinguishes_information_warning_and_error() {
        for status in [Status::Idle, Status::Checking, Status::Running] {
            assert_eq!(
                Notice::from_reading(reading(status, false)).severity,
                Severity::Info
            );
        }
        assert_eq!(
            Notice::from_reading(reading(Status::Failed(ErrorCode::NotRunning), false)).severity,
            Severity::Warning
        );
        for error in [
            ErrorCode::AccessDenied,
            ErrorCode::Timeout,
            ErrorCode::UnsupportedVersion,
            ErrorCode::InvalidFrame,
            ErrorCode::Internal,
        ] {
            assert_eq!(
                Notice::from_reading(reading(Status::Failed(error), false)).severity,
                Severity::Error
            );
        }
    }

    #[test]
    fn logging_warning_does_not_hide_status_or_error() {
        let warning = Notice::from_reading(reading(Status::Running, true));
        assert_eq!(warning.severity, Severity::Warning);
        assert_eq!(warning.status, Status::Running.label());
        assert!(warning.log_failed);
        let failure = Notice::from_reading(reading(Status::Failed(ErrorCode::Timeout), true));
        assert_eq!(failure.severity, Severity::Error);
        assert!(failure.log_failed);
        assert_eq!(failure.status, Status::Failed(ErrorCode::Timeout).label());
    }

    #[test]
    fn background_failures_do_not_open_dialog_and_escape_dismisses() {
        let ctx = egui::Context::default();
        let mut dialog = StatusDialog::default();
        let failed = reading(Status::Failed(ErrorCode::AccessDenied), false);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            dialog.draw(ctx, failed);
        });
        assert!(!dialog.open);
        dialog.open();
        let out = ctx.run(egui::RawInput::default(), |ctx| {
            dialog.draw(ctx, failed);
        });
        assert!(dialog.open);
        assert!(!out.shapes.is_empty());
        let _ = ctx.run(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                dialog.draw(ctx, reading(Status::Running, false));
            },
        );
        assert!(!dialog.open);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            dialog.draw(ctx, failed);
        });
        assert!(!dialog.open);
    }
}
