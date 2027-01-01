//! Local selection is distinct from an open detail or conversation.
use super::*;
use egui::ImeEvent::{Enabled, Preedit};
use egui::{Event, Key, Modifiers};

#[derive(Default)]
pub(super) struct Navigation {
    pub(super) target: Option<PeerKey>,
    composing: bool,
}

impl Navigation {
    // Intercept before the single-line editor consumes Enter and loses focus.
    pub(super) fn input(&mut self, ui: &egui::Ui, id: egui::Id) -> Option<Key> {
        if !ui.memory(|m| m.has_focus(id))
            || !ui.input(|i| i.focused)
            || egui::Popup::is_any_open(ui.ctx())
        {
            *self = Self::default();
            return None;
        }
        let mut blocked = self.composing;
        let mut command = None;
        ui.input_mut(|input| {
            input.events.retain(|event| {
                match event {
                    Event::Ime(ime) => {
                        blocked = true;
                        self.composing = matches!(ime, Enabled | Preedit(_));
                    }
                    Event::Text(_) | Event::Paste(_) | Event::Cut => blocked = true,
                    Event::PointerButton { .. } => blocked = true,
                    Event::Key {
                        key: key @ (Key::ArrowUp | Key::ArrowDown | Key::Enter),
                        pressed: true,
                        repeat,
                        modifiers,
                        ..
                    } if *modifiers == Modifiers::NONE => {
                        // Never select and activate from the same event batch.
                        if !*repeat || *key != Key::Enter {
                            blocked |= command.replace(*key).is_some();
                        }
                        return false;
                    }
                    _ => {}
                }
                true
            });
        });
        if blocked {
            self.target = None;
            return None;
        }
        command
    }
}

impl DevicesPanel {
    // Return a transient scroll position, never an index for later activation.
    pub(super) fn navigate(&mut self, command: Key) -> Option<usize> {
        let DeviceView::Snapshot(snapshot) = &self.reading.view else {
            return None;
        };
        let rows = snapshot.rows();
        let indices = self.list.indices();
        let last = indices.len().checked_sub(1)?;
        let target = self.navigation.target.as_ref();
        let current = indices.iter().position(|&i| Some(&rows[i].key) == target);
        self.clicks.cancel();
        let next = match command {
            Key::ArrowDown => current.map_or(0, |i| (i + 1).min(last)),
            Key::ArrowUp => current.map_or(last, |i| i.saturating_sub(1)),
            Key::Enter => {
                let index = current?;
                self.selected = self.navigation.target.take();
                return Some(index);
            }
            _ => return None,
        };
        self.navigation.target = Some(rows[indices[next]].key.clone());
        Some(next)
    }
}
