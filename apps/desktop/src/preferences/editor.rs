//! One unsaved draft across all settings pages. No file or IPC operations.
use super::Failure;
use super::logging::Overrides;
use super::model::{LogLevel, Preferences, Theme};
use super::network::Network;
use crate::about::About;
use eframe::egui;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Profile,
    Appearance,
    Notifications,
    Logging,
    Network,
    About,
}

pub(super) enum Action {
    None,
    Cancel,
    Save,
    Reload,
}

pub(super) struct Editor {
    pub(super) draft: Preferences,
    page: Page,
    about: About,
    id: egui::Id,
}

impl Editor {
    pub(super) fn new(draft: Preferences, generation: u64) -> Self {
        Self {
            draft,
            page: Page::Profile,
            about: About::default(),
            id: egui::Id::new(("desktop_settings", generation)),
        }
    }

    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        busy: bool,
        error: Option<Failure>,
        network: &mut Network,
    ) -> Action {
        let size = ctx.content_rect().size();
        let result = egui::Modal::new(self.id).show(ctx, |ui| {
            ui.set_width((size.x - 48.0).clamp(160.0, 500.0));
            // Reserve room for validation and recovery controls as pages change.
            let height = (size.y - 64.0).clamp(100.0, 420.0);
            ui.set_height(height);
            egui::ScrollArea::vertical()
                .max_height(height)
                .show(ui, |ui| self.contents(ui, busy, error, network))
                .inner
        });
        if busy {
            return Action::None;
        }
        if result.should_close() {
            return Action::Cancel;
        }
        result.inner
    }

    fn contents(
        &mut self,
        ui: &mut egui::Ui,
        busy: bool,
        error: Option<Failure>,
        network: &mut Network,
    ) -> Action {
        ui.heading("Settings");
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.page, Page::Profile, "Profile");
                ui.selectable_value(&mut self.page, Page::Appearance, "Appearance");
                ui.selectable_value(&mut self.page, Page::Notifications, "Notifications");
                ui.selectable_value(&mut self.page, Page::Logging, "Logging");
                ui.selectable_value(&mut self.page, Page::Network, "Network");
                ui.selectable_value(&mut self.page, Page::About, "About");
            });
            ui.separator();
            if self.page != Page::Network {
                network.clear();
            }
            if self.page != Page::About {
                self.about = About::default();
            }
            match self.page {
                Page::About => self.about.draw(ui),
                Page::Network => network.draw(ui),
                Page::Profile => self.profile(ui),
                Page::Appearance => self.appearance(ui),
                Page::Logging => self.logging(ui),
                Page::Notifications => {
                    ui.checkbox(&mut self.draft.message_alerts, "Show new message alerts");
                    ui.label("No message preview. This does not start receiving messages.");
                }
            }
        });
        ui.separator();
        if busy {
            ui.label("Updating preferences...");
            return Action::None;
        }
        if self.page == Page::About {
            if ui.button("Cancel").clicked() {
                return Action::Cancel;
            }
            return Action::None;
        }
        if let Some(reason) = error {
            ui.label(reason.label());
            ui.small("Reloading will discard your edits.");
        }
        let invalid = self.draft.invalid_field();
        if let Some(message) = invalid {
            ui.label(message);
        }
        ui.horizontal_wrapped(|ui| {
            if error.is_some() {
                if ui.button("Reload from disk").clicked() {
                    return Action::Reload;
                }
            } else if ui
                .add_enabled(invalid.is_none(), egui::Button::new("Save settings"))
                .clicked()
            {
                return Action::Save;
            }
            if ui.button("Cancel").clicked() {
                return Action::Cancel;
            }
            Action::None
        })
        .inner
    }

    fn profile(&mut self, ui: &mut egui::Ui) {
        ui.label("Only shown on this computer. Network identity stays unchanged.");
        ui.label("Nickname");
        ui.add(egui::TextEdit::singleline(&mut self.draft.nickname).char_limit(65));
        ui.label("Device display name");
        ui.add(egui::TextEdit::singleline(&mut self.draft.device_alias).char_limit(65));
        ui.small("64 characters max. No outer spaces, controls or direction overrides.");
    }

    fn logging(&mut self, ui: &mut egui::Ui) {
        let overrides = Overrides::read();
        ui.label("Desktop file logging");
        if overrides.level {
            ui.small("LANLINK_LOG_LEVEL overrides this choice.");
        }
        ui.horizontal_wrapped(|ui| {
            let level = &mut self.draft.log_level;
            ui.radio_value(level, None, "Default (Info)");
            for (value, label) in [
                (LogLevel::Trace, "Trace"),
                (LogLevel::Debug, "Debug"),
                (LogLevel::Info, "Info"),
                (LogLevel::Warn, "Warn"),
                (LogLevel::Error, "Error"),
                (LogLevel::Off, "Off"),
            ] {
                ui.radio_value(level, Some(value), label);
            }
        });
        ui.label("Log directory");
        if overrides.directory {
            ui.small("LANLINK_LOG_DIR overrides this location.");
        }
        let path = self.draft.log_directory.get_or_insert_with(String::new);
        ui.add(
            egui::TextEdit::singleline(path)
                .desired_width(f32::INFINITY)
                .hint_text("Leave blank for the default directory")
                .char_limit(1025),
        );
        if path.is_empty() {
            self.draft.log_directory = None;
        }
        ui.small("Use an absolute local path under an existing folder.");
        ui.small("Choose a new or private folder. Old LanLink logs there may expire.");
        ui.small("After saving, use Refresh status to check logging.");
    }

    fn appearance(&mut self, ui: &mut egui::Ui) {
        ui.label("Theme");
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut self.draft.theme, Theme::Light, "Light");
            ui.radio_value(&mut self.draft.theme, Theme::Dark, "Dark");
            ui.radio_value(&mut self.draft.theme, Theme::System, "System");
        });
        ui.label("Font size");
        let mut custom = self.draft.font_size.is_some();
        if ui.checkbox(&mut custom, "Custom size").changed() {
            self.draft.font_size = custom.then_some(16);
        }
        if let Some(size) = &mut self.draft.font_size {
            ui.add(egui::Slider::new(size, 12..=24).suffix(" pt"));
        } else {
            ui.small("Using the default font size.");
        }
    }
}
