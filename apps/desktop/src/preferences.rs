//! Preference persistence is independent of the explicit discovery action.
mod editor;
mod logging;
mod model;
mod network;
mod store;

use editor::{Action, Editor};
use eframe::egui;
pub(crate) use logging::Output;
use model::Preferences;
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
            Self::Version => "Unsupported preferences version. Use a compatible release.",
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
    output: Output,
    directory: Option<PathBuf>,
    current: Document,
    error: Option<Failure>,
    work: Option<Work>,
    saved: bool,
    editor: Option<Editor>,
    network: network::Network,
    generation: u64,
}

impl Session {
    pub fn open(root: Option<&Path>) -> Self {
        let directory = root.map(|dir| dir.join("preferences"));
        let result = directory.as_deref().map(Document::load).transpose();
        let (current, error) = match result {
            Ok(doc) => (doc.unwrap_or_default(), None),
            Err(reason) => (Document::default(), Some(reason)),
        };
        let output = Output::default();
        output.update(&current.value);
        Self {
            output,
            directory,
            current,
            error,
            work: None,
            saved: false,
            editor: None,
            network: network::Network::default(),
            generation: 0,
        }
    }

    pub fn output(&self) -> Output {
        self.output.clone()
    }

    pub fn apply(&self, ctx: &egui::Context, alerts: &mut bool) {
        self.current.value.apply(ctx);
        *alerts = self.current.value.message_alerts;
    }

    fn start(&mut self, reload: bool, alerts: bool) {
        let mut value = self.current.value.clone();
        value.message_alerts = alerts;
        self.submit(reload, value);
    }

    fn submit(&mut self, reload: bool, value: Preferences) {
        let Some(dir) = self.directory.clone() else {
            return;
        };
        if self.work.is_some() || (!reload && self.error.is_some()) {
            return;
        }
        self.saved = false;
        let mut doc = self.current.clone();
        doc.value = value;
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
                self.output.update(&self.current.value);
                self.error = None;
                self.saved = !work.reload;
                self.editor = None;
                self.network.clear();
                self.apply(ctx, alerts);
            }
            Err(reason) => self.error = Some(reason),
        }
    }

    pub fn editing(&self) -> bool {
        self.editor.is_some()
    }

    fn edit(&mut self, alerts: bool) {
        if self.directory.is_none() || self.work.is_some() || self.editing() {
            return;
        }
        let mut draft = self.current.value.clone();
        draft.message_alerts = alerts;
        // Keep text-edit undo state separate across cancelled sessions.
        self.generation = self.generation.wrapping_add(1);
        self.editor = Some(Editor::new(draft, self.generation));
        self.saved = false;
    }

    pub fn dialog(&mut self, ctx: &egui::Context, daemon: String) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        self.network.daemon = daemon;
        match editor.show(ctx, self.work.is_some(), self.error, &mut self.network) {
            Action::Cancel => {
                self.network.clear();
                self.editor = None;
            }
            Action::Save => {
                let draft = editor.draft.clone();
                self.submit(false, draft);
            }
            Action::Reload => self.start(true, false),
            Action::None => {}
        }
    }

    pub fn draw(&mut self, ui: &mut egui::Ui, alerts: &mut bool) {
        if self.directory.is_none() {
            return;
        }
        self.poll(ui.ctx(), alerts);
        if self.editing() {
            return;
        }
        self.network.clear();
        self.network.progress(ui);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(self.work.is_none(), egui::Button::new("Settings"))
                .clicked()
            {
                self.edit(*alerts);
            }
            let value = &self.current.value;
            if !value.nickname.is_empty() {
                ui.add(egui::Label::new(format!("Nickname: {}", value.nickname)).truncate());
            }
            if !value.device_alias.is_empty() {
                ui.add(egui::Label::new(format!("Device: {}", value.device_alias)).truncate());
            }
        });
        ui.add_enabled(
            self.work.is_none(),
            egui::Checkbox::new(alerts, "New message alerts (no preview)"),
        );
        if self.work.is_some() {
            ui.small("Updating preferences...");
        } else if let Some(reason) = self.error {
            ui.label(reason.label());
            if *alerts != self.current.value.message_alerts {
                ui.small("Reload will replace your unsaved alert choice.");
            }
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
