//! Ordinary GUI owners only. One background slot; no network side effects.
mod model;
mod store;

use eframe::egui;
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};
use store::Document;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Failure {
    Access,
    Invalid,
    Version,
    Changed,
    #[cfg(target_os = "linux")]
    Sync,
}

impl Failure {
    fn label(self) -> &'static str {
        match self {
            Self::Access => "Preferences unavailable. Check file access and permissions.",
            Self::Invalid => "Invalid preferences. Repair the file before reloading.",
            Self::Version => "Unsupported preferences version. Original file preserved.",
            Self::Changed => "Preferences changed on disk. Reload before saving.",
            #[cfg(target_os = "linux")]
            Self::Sync => "File replaced but directory sync failed. Reload to check.",
        }
    }
}

impl From<std::io::Error> for Failure {
    fn from(_: std::io::Error) -> Self {
        Self::Access
    }
}

struct Work {
    reload: bool,
    handle: JoinHandle<Result<Document, Failure>>,
}

pub struct Session {
    directory: Option<PathBuf>,
    current: Document,
    error: Option<Failure>,
    work: Option<Work>,
    saved: bool,
}

impl Session {
    pub fn open(root: Option<&Path>) -> Self {
        let directory = root.map(|dir| dir.join("preferences"));
        let result = directory.as_deref().map(Document::load).transpose();
        let (current, error) = match result {
            Ok(doc) => (doc.unwrap_or_default(), None),
            Err(reason) => (Document::default(), Some(reason)),
        };
        Self {
            directory,
            current,
            error,
            work: None,
            saved: false,
        }
    }

    pub fn apply(&self, ctx: &egui::Context, alerts: &mut bool) {
        self.current.value.apply(ctx);
        *alerts = self.current.value.message_alerts;
    }

    fn start(&mut self, reload: bool, alerts: bool) {
        let Some(dir) = self.directory.clone() else {
            return;
        };
        if self.work.is_some() || (!reload && self.error.is_some()) {
            return;
        }
        self.saved = false;
        let mut doc = self.current.clone();
        doc.value.message_alerts = alerts;
        let worker = thread::Builder::new()
            .name("desktop-preferences".to_owned())
            .spawn(move || {
                if reload {
                    Document::load(&dir)
                } else {
                    doc.save(&dir)
                }
            });
        match worker {
            Ok(handle) => self.work = Some(Work { reload, handle }),
            Err(_) => self.error = Some(Failure::Access),
        }
    }

    fn poll(&mut self, ctx: &egui::Context, alerts: &mut bool) {
        if self.work.as_ref().is_none_or(|w| !w.handle.is_finished()) {
            return;
        }
        let Some(work) = self.work.take() else {
            return;
        };
        match work.handle.join().unwrap_or(Err(Failure::Access)) {
            Ok(doc) => {
                self.current = doc;
                self.error = None;
                self.saved = !work.reload;
                if work.reload {
                    self.apply(ctx, alerts);
                }
            }
            Err(reason) => self.error = Some(reason),
        }
    }

    pub fn draw(&mut self, ui: &mut egui::Ui, alerts: &mut bool) {
        if self.directory.is_none() {
            return;
        }
        self.poll(ui.ctx(), alerts);
        ui.add_enabled(
            self.work.is_none(),
            egui::Checkbox::new(alerts, "New message alerts (no preview)"),
        );
        if self.work.is_some() {
            ui.small("Updating preferences...");
        } else if let Some(reason) = self.error {
            ui.label(reason.label());
            if ui.button("Reload preferences from disk").clicked() {
                self.start(true, *alerts);
            }
        } else if *alerts != self.current.value.message_alerts || !self.current.exists() {
            ui.horizontal_wrapped(|ui| {
                if *alerts != self.current.value.message_alerts {
                    ui.small("Unsaved alert preference.");
                }
                if ui.button("Save preferences").clicked() {
                    self.start(false, *alerts);
                }
            });
        } else if self.saved {
            ui.small("Preferences saved.");
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Keep instance ownership through an explicitly requested save.
        if let Some(work) = self.work.take()
            && !matches!(work.handle.join(), Ok(Ok(_)))
        {
            eprintln!("Desktop preference update failed");
        }
    }
}
