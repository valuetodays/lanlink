//! One unsaved draft across all settings pages. No file or IPC operations.
use super::Failure;
use super::model::{Preferences, Theme};
use eframe::egui;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Profile,
    Appearance,
    Notifications,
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
    id: egui::Id,
}

impl Editor {
    pub(super) fn new(draft: Preferences, generation: u64) -> Self {
        Self {
            draft,
            page: Page::Profile,
            id: egui::Id::new(("desktop_settings", generation)),
        }
    }

    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        busy: bool,
        error: Option<Failure>,
    ) -> Action {
        let size = ctx.content_rect().size();
        let result = egui::Modal::new(self.id).show(ctx, |ui| {
            ui.set_width((size.x - 48.0).clamp(160.0, 500.0));
            // Reserve room for validation and recovery controls as pages change.
            let height = (size.y - 64.0).clamp(100.0, 420.0);
            ui.set_height(height);
            egui::ScrollArea::vertical()
                .max_height(height)
                .show(ui, |ui| self.contents(ui, busy, error))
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

    fn contents(&mut self, ui: &mut egui::Ui, busy: bool, error: Option<Failure>) -> Action {
        ui.heading("Settings");
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.page, Page::Profile, "Profile");
                ui.selectable_value(&mut self.page, Page::Appearance, "Appearance");
                ui.selectable_value(&mut self.page, Page::Notifications, "Notifications");
            });
            ui.separator();
            match self.page {
                Page::Profile => self.profile(ui),
                Page::Appearance => self.appearance(ui),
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
        if let Some(reason) = error {
            ui.label(reason.label());
            ui.small("Reloading will discard your edits.");
        }
        let invalid = self.draft.invalid_name();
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
