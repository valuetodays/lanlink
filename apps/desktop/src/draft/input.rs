//! Only the focused conversation editor owns these keystrokes.
use super::{MAX_DATAGRAM_BYTES, editor_id};
use eframe::egui::{self, Event, ImeEvent, Key, Modifiers};

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Input {
    preedit: Option<String>,
    pub(super) blocked: bool,
}

impl Input {
    pub(super) fn prepare(&mut self, ui: &egui::Ui) -> bool {
        let focused = ui.memory(|m| m.has_focus(editor_id()));
        let mut enter = false;
        ui.input_mut(|input| {
            // Key and commit can arrive in either order in the same frame.
            self.blocked = !input.focused
                || self.preedit.is_some()
                || input.events.iter().any(|e| matches!(e, Event::Ime(_)));
            if !focused || !input.focused {
                self.preedit = None;
                return;
            }
            input.events.retain_mut(|event| match event {
                Event::Ime(ImeEvent::Enabled) => {
                    self.preedit = Some(String::new());
                    false
                }
                Event::Ime(ImeEvent::Preedit(value)) => {
                    self.preedit = Some(if value.len() <= MAX_DATAGRAM_BYTES {
                        std::mem::take(value)
                    } else {
                        String::new()
                    });
                    false
                }
                Event::Ime(ImeEvent::Disabled) => {
                    self.preedit = None;
                    false
                }
                Event::Ime(ImeEvent::Commit(value)) => {
                    // Keep predictions out of the draft and undo history.
                    // Only the final edit can replace the user's selection.
                    self.preedit = None;
                    if value.is_empty() {
                        return false;
                    }
                    *event = Event::Text(std::mem::take(value));
                    true
                }
                Event::Key {
                    key: Key::Enter,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } => {
                    if self.blocked || *repeat {
                        return false;
                    }
                    enter |= *modifiers == Modifiers::NONE;
                    *modifiers == Modifiers::SHIFT
                }
                Event::Key { .. } | Event::Text(_) | Event::Paste(_) | Event::Cut => {
                    self.preedit.is_none()
                }
                _ => true,
            });
        });
        enter
    }

    pub(super) fn preview(&mut self, ui: &mut egui::Ui) {
        if !ui.memory(|m| m.has_focus(editor_id())) {
            self.preedit = None;
        }
        if let Some(text) = &self.preedit {
            ui.small(format!("Composing: {text}"));
        }
    }
}
