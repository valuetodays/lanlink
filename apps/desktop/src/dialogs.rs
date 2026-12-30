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
            Status::Stale => (
                Severity::Warning,
                "Refresh status to check the local Daemon after the connection change.",
            ),
            Status::Running => (
                Severity::Info,
                "The last status check succeeded. This is not a LAN connectivity test.",
            ),
            Status::Failed(ErrorCode::NotRunning) => (
                Severity::Warning,
                "Refresh status before starting a local Daemon separately.",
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

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn dismiss(&mut self) {
        self.open = false;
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

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum ExitState {
    #[default]
    Idle,
    Pending,
    Approved,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ExitChoice {
    Cancel,
    Minimize,
    Confirm,
}

/// Only the Desktop viewport may close. Never request Daemon shutdown here.
#[derive(Default)]
pub struct ExitDialog {
    state: ExitState,
}

impl ExitDialog {
    pub fn pending(&self) -> bool {
        self.state == ExitState::Pending
    }

    pub(crate) fn request(&mut self) {
        if self.state == ExitState::Idle {
            self.state = ExitState::Pending;
        }
    }

    pub fn intercept_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|input| input.viewport().close_requested())
            && self.state != ExitState::Approved
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.request();
        }
    }

    fn resolve(&mut self, ctx: &egui::Context, choice: ExitChoice) {
        if !self.pending() {
            return;
        }
        match choice {
            ExitChoice::Cancel => self.state = ExitState::Idle,
            ExitChoice::Minimize => {
                self.state = ExitState::Idle;
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
            ExitChoice::Confirm => {
                self.state = ExitState::Approved;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    pub fn draw(&mut self, ctx: &egui::Context) {
        if !self.pending() {
            return;
        }
        let result = egui::Modal::new(egui::Id::new("exit_desktop")).show(ctx, |ui| {
            ui.heading("Exit LanLink Desktop?");
            ui.label("Closing Desktop does not stop the local Daemon.");
            ui.horizontal(|ui| {
                let cancel = ui.button("Cancel").clicked();
                let minimize = ui.button("Minimize").clicked();
                let confirm = ui.button("Exit Desktop").clicked();
                if cancel {
                    Some(ExitChoice::Cancel)
                } else if minimize {
                    Some(ExitChoice::Minimize)
                } else if confirm {
                    Some(ExitChoice::Confirm)
                } else {
                    None
                }
            })
            .inner
        });
        if let Some(choice) = result.inner {
            self.resolve(ctx, choice);
        } else if result.should_close() {
            self.resolve(ctx, ExitChoice::Cancel);
        }
    }

    // Explicit native smoke mode has no human operator.
    pub fn approve_smoke_exit(&mut self, ctx: &egui::Context) {
        self.request();
        self.resolve(ctx, ExitChoice::Confirm);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(status: Status, log_failed: bool) -> Reading {
        Reading { status, log_failed }
    }

    #[test]
    fn stale_reading_only_recommends_a_fresh_check() {
        let notice = Notice::from_reading(reading(Status::Stale, true));
        assert_eq!(notice.severity, Severity::Warning);
        assert!(notice.log_failed && notice.guidance.starts_with("Refresh status"));
        assert!(!notice.guidance.contains("Start"));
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

    fn close_input() -> egui::RawInput {
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        input
    }

    fn has_close(output: &egui::FullOutput) -> bool {
        output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .any(|command| matches!(command, egui::ViewportCommand::Close))
    }

    fn has_cancel_close(output: &egui::FullOutput) -> bool {
        output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .any(|command| matches!(command, egui::ViewportCommand::CancelClose))
    }

    #[test]
    fn native_close_requests_are_intercepted_and_coalesced() {
        let ctx = egui::Context::default();
        let mut exit = ExitDialog::default();
        for _ in 0..2 {
            let output = ctx.run(close_input(), |ctx| exit.intercept_close(ctx));
            assert!(has_cancel_close(&output));
            assert!(!has_close(&output));
            assert!(exit.pending());
        }
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            exit.resolve(ctx, ExitChoice::Cancel);
        });
        assert!(!has_close(&output));
        assert_eq!(exit.state, ExitState::Idle);
        let output = ctx.run(close_input(), |ctx| exit.intercept_close(ctx));
        assert!(has_cancel_close(&output));
        assert!(exit.pending());
    }

    #[test]
    fn minimize_from_close_keeps_taskbar_access_and_never_approves_exit() {
        let ctx = egui::Context::default();
        let mut exit = ExitDialog::default();
        let output = ctx.run(close_input(), |ctx| {
            exit.intercept_close(ctx);
            exit.resolve(ctx, ExitChoice::Minimize);
        });
        assert!(has_cancel_close(&output) && !has_close(&output));
        let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
        let mut minimized = false;
        for cmd in commands {
            assert!(!matches!(cmd, egui::ViewportCommand::Visible(false)));
            minimized |= matches!(cmd, egui::ViewportCommand::Minimized(true));
        }
        assert!(minimized);
        assert_eq!(exit.state, ExitState::Idle);
    }

    #[test]
    fn confirmation_is_required_and_emits_close_only_once() {
        let ctx = egui::Context::default();
        let mut exit = ExitDialog::default();
        let ignored = ctx.run(egui::RawInput::default(), |ctx| {
            exit.resolve(ctx, ExitChoice::Confirm);
        });
        assert!(!has_close(&ignored));
        exit.request();
        let approved = ctx.run(egui::RawInput::default(), |ctx| {
            exit.resolve(ctx, ExitChoice::Confirm);
        });
        assert!(has_close(&approved));
        assert_eq!(exit.state, ExitState::Approved);
        let output = ctx.run(close_input(), |ctx| {
            exit.intercept_close(ctx);
            exit.resolve(ctx, ExitChoice::Confirm);
        });
        assert!(!has_cancel_close(&output));
        assert!(!has_close(&output));
    }

    #[test]
    fn escape_cancels_exit_modal_without_approving_close() {
        let ctx = egui::Context::default();
        let mut exit = ExitDialog::default();
        let output = ctx.run(close_input(), |ctx| {
            exit.intercept_close(ctx);
            exit.draw(ctx);
        });
        assert!(has_cancel_close(&output));
        assert!(!output.shapes.is_empty());
        assert!(exit.pending());
        let output = ctx.run(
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
            |ctx| exit.draw(ctx),
        );
        assert_eq!(exit.state, ExitState::Idle);
        assert!(!has_close(&output));
    }
}
