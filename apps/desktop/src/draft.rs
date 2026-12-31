//! Bounded in-memory drafts keyed by the complete device observation. No logging or persistence.
use eframe::egui::{self, TextBuffer};
use lanlink_core::ipmsg_discovery::MAX_DATAGRAM_BYTES;
use lanlink_core::ipmsg_text::{TextEncoding, message};
use lanlink_core::peer_table::PeerKey;
use std::collections::BTreeMap;
use std::ops::Range;

mod input;

#[derive(Default)]
struct Body {
    retry: bool,
    text: String,
    rejection: Option<&'static str>,
}

impl TextBuffer for Body {
    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Self>()
    }

    fn is_mutable(&self) -> bool {
        true
    }

    fn as_str(&self) -> &str {
        &self.text
    }

    fn insert_text(&mut self, text: &str, index: usize) -> usize {
        if text.is_empty() {
            return 0;
        }
        if text.len() > MAX_DATAGRAM_BYTES - self.text.len() {
            self.rejection = Some("Edit rejected. The draft exceeds the byte limit.");
            return 0;
        }
        if message(TextEncoding::Utf8, text.as_bytes()).is_err() {
            self.rejection = Some("Edit rejected. Unsupported control character.");
            return 0;
        }
        self.text.insert_text(text, index)
    }

    fn delete_char_range(&mut self, range: Range<usize>) {
        self.text.delete_char_range(range);
    }
}

const LIMIT: usize = 16;

struct Saved {
    body: Body,
    warning: Option<&'static str>,
}

#[derive(Default)]
pub struct Draft {
    saved: BTreeMap<PeerKey, Saved>,
    peer: Option<PeerKey>,
    body: Body,
    input: input::Input,
    reset: bool,
    warning: Option<&'static str>,
}

fn editor_id() -> egui::Id {
    egui::Id::new("conversation-draft")
}

fn reset_editor(ctx: &egui::Context) {
    let id = editor_id();
    ctx.memory_mut(|memory| memory.surrender_focus(id));
    ctx.data_mut(|data| data.remove::<egui::text_edit::TextEditState>(id));
}

impl Draft {
    pub fn clear_all(&mut self) {
        self.saved.clear();
        self.discard();
    }

    pub fn retain_saved(&mut self, keep: impl Fn(&PeerKey) -> bool) {
        self.saved.retain(|key, _| keep(key));
    }

    pub fn saved_keys(&self) -> impl Iterator<Item = &PeerKey> {
        self.saved.keys()
    }

    pub fn has_text(&self, key: &PeerKey) -> bool {
        self.saved.contains_key(key)
            || (self.peer.as_ref() == Some(key) && !self.body.text.is_empty())
    }

    pub fn suspend(&mut self, ctx: &egui::Context) {
        // Drop transient composition, never the bound body or its retry flag.
        self.input = input::Input::default();
        if self.reset {
            reset_editor(ctx);
        } else {
            ctx.memory_mut(|memory| memory.surrender_focus(editor_id()));
        }
    }

    pub fn discard(&mut self) {
        self.peer = None;
        self.input = input::Input::default();
        self.body = Body::default();
        self.warning = None;
        self.reset = true;
    }

    pub fn park(&mut self) {
        if let Some(old) = self.peer.take()
            && !self.body.text.is_empty()
        {
            let saved = Saved {
                body: std::mem::take(&mut self.body),
                warning: self.warning.take(),
            };
            self.saved.insert(old, saved);
        }
        self.discard();
    }

    pub fn bind(&mut self, ctx: &egui::Context, key: Option<&PeerKey>) {
        if self.peer.as_ref() != key {
            if let Some(next) = key {
                let restore = self.saved.remove(next);
                self.park();
                self.peer = Some(next.clone());
                if let Some(saved) = restore {
                    self.body = saved.body;
                    self.warning = saved.warning;
                }
            } else {
                self.discard();
            }
        }
        if std::mem::take(&mut self.reset) {
            // Widget undo history must not survive a change of recipient.
            reset_editor(ctx);
        }
    }

    pub fn stage_retry(&mut self, ctx: &egui::Context, peer: &PeerKey, body: &str) -> bool {
        if self.saved.len() >= LIMIT
            || self.text_for(peer) != Some("")
            || body.trim().is_empty()
            || ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Ime(_))))
        {
            return false;
        }
        let mut candidate = Body::default();
        if candidate.insert_text(body, 0) == 0 {
            return false;
        }
        candidate.retry = true;
        self.body = candidate;
        reset_editor(ctx);
        true
    }

    pub fn retrying(&self) -> bool {
        self.body.retry
    }

    fn finish_edit(&mut self, before: String) -> bool {
        if let Some(reason) = self.body.rejection.take() {
            // Replacing a selection deletes it before insert_text. Roll back
            // the entire edit, including the deletion, on rejected input.
            self.body.text = before;
            self.warning = Some(reason);
            return false;
        }
        // Deleting all text is reversible. Undo must not turn a retry into a normal send.
        if before != self.body.text {
            self.warning = None;
        }
        true
    }

    pub fn submitted(&mut self, ctx: &egui::Context) {
        self.body = Body::default();
        self.warning = None;
        self.input = input::Input::default();
        reset_editor(ctx);
        ctx.memory_mut(|memory| memory.request_focus(editor_id()));
    }

    pub fn text_for(&self, peer: &PeerKey) -> Option<&str> {
        if self.peer.as_ref() != Some(peer) || self.warning.is_some() || self.input.blocked {
            return None;
        }
        Some(&self.body.text)
    }

    pub fn draw(&mut self, ui: &mut egui::Ui) -> bool {
        if self.peer.is_none() {
            return false;
        }
        if self.saved.len() >= LIMIT {
            ui.label("16 drafts in use. Clear a marked draft to start another.");
            return false;
        }
        if self.retrying() {
            ui.label("Possible duplicate. Check the recipient and text before resending.");
        } else {
            ui.label("Draft · Shift+Enter for a new line");
        }
        ui.small("Switching keeps drafts. Closing clears this one. Stop or disconnect clears all.");
        let enter = self.input.prepare(ui);
        let before = self.body.text.clone();
        egui::ScrollArea::vertical()
            .max_height(160.0)
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.body)
                        .id(editor_id())
                        .return_key(egui::KeyboardShortcut::new(
                            egui::Modifiers::SHIFT,
                            egui::Key::Enter,
                        ))
                        .desired_rows(4)
                        .desired_width(f32::INFINITY)
                        .hint_text("Type a draft here"),
                );
            });
        self.input.preview(ui);
        if !self.finish_edit(before) {
            reset_editor(ui.ctx());
        }
        ui.horizontal_wrapped(|ui| {
            ui.small(format!(
                "{} / {MAX_DATAGRAM_BYTES} UTF-8 bytes (draft)",
                self.body.text.len()
            ));
            let empty = self.body.text.is_empty();
            if empty && !self.retrying() {
                if self.warning.is_some() && ui.button("Dismiss").clicked() {
                    self.warning = None;
                }
                return;
            }
            let action = match empty {
                true => "Cancel retry",
                false => "Clear draft",
            };
            if ui.button(action).clicked() {
                self.body = Body::default();
                self.warning = None;
                reset_editor(ui.ctx());
            }
        });
        if let Some(reason) = self.warning {
            ui.label(reason);
        }
        enter && !self.retrying() && ui.memory(|m| m.has_focus(editor_id()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(host: &[u8]) -> PeerKey {
        PeerKey {
            interface_scope: 1,
            endpoint: "192.0.2.2:2425".parse().unwrap(),
            sender_name: b"demo".to_vec(),
            sender_host: host.to_vec(),
        }
    }

    #[test]
    fn retry_preserves_existing_edits_and_stays_explicit_across_switches() {
        let ctx = egui::Context::default();
        let mut draft = Draft::default();
        let first = peer(b"first");
        let second = peer(b"second");
        draft.bind(&ctx, Some(&first));
        assert!(!draft.stage_retry(&ctx, &second, "other"));
        assert!(!draft.stage_retry(&ctx, &first, "bad\0body"));
        draft.input.blocked = true;
        assert!(!draft.stage_retry(&ctx, &first, "ime"));
        draft.input.blocked = false;
        assert!(draft.stage_retry(&ctx, &first, "one\n二"));
        assert!(!draft.stage_retry(&ctx, &first, "replace"));
        draft.bind(&ctx, Some(&second));
        assert!(!draft.retrying());
        draft.bind(&ctx, Some(&first));
        assert!(draft.retrying() && draft.text_for(&first) == Some("one\n二"));
        draft.submitted(&ctx);
        assert!(!draft.retrying());
    }

    #[test]
    fn draft_counts_utf8_bytes_and_rejects_whole_replacement() {
        let mut draft = Draft::default();
        let body = &mut draft.body;
        assert_eq!(body.insert_text("你\n好\t", 0), 4);
        assert_eq!(body.text.len(), 8);
        let fill = "a".repeat(MAX_DATAGRAM_BYTES - 8);
        assert_eq!(body.insert_text(&fill, 4), fill.len());
        let before = body.text.clone();
        body.delete_char_range(4..5);
        assert_eq!(body.insert_text("界", 4), 0);
        assert!(!draft.finish_edit(before.clone()));
        assert!(draft.body.text == before);
        assert!(draft.warning.is_some());
    }

    #[test]
    fn invalid_controls_cannot_partially_replace_a_selection() {
        for bad in ["a\0b", "a\rb", "\u{7f}"] {
            let mut draft = Draft::default();
            draft.body.insert_text("keep", 0);
            let before = draft.body.text.clone();
            draft.body.delete_char_range(0..4);
            assert_eq!(draft.body.insert_text(bad, 0), 0);
            assert!(!draft.finish_edit(before));
            assert!(draft.body.text == "keep");
        }
    }

    #[test]
    fn dismiss_empty_rejection_before_staging_a_manual_retry() {
        let ctx = egui::Context::default();
        let mut draft = Draft::default();
        let key = peer(b"host");
        draft.bind(&ctx, Some(&key));
        let frame = |draft: &mut Draft, events| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(!draft.draw(ui));
                });
            });
            output.shapes.iter().find_map(|item| match &item.shape {
                egui::Shape::Text(text) if text.galley.text() == "Dismiss" => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
        };
        assert!(frame(&mut draft, vec![]).is_none());
        ctx.memory_mut(|m| m.request_focus(editor_id()));
        let paste = egui::Event::Paste("x".repeat(MAX_DATAGRAM_BYTES + 1));
        frame(&mut draft, vec![paste]);
        assert!(draft.body.text.is_empty() && draft.warning.is_some());
        assert!(!draft.stage_retry(&ctx, &key, "retry"));
        let pos = frame(&mut draft, vec![]).expect("missing Dismiss button");
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &mut draft,
            vec![egui::Event::PointerMoved(pos), button(true)],
        );
        frame(&mut draft, vec![button(false)]);
        assert!(frame(&mut draft, vec![]).is_none());
        assert_eq!(draft.text_for(&key), Some(""));
        assert!(draft.stage_retry(&ctx, &key, "retry"));
        assert!(draft.retrying());
    }

    #[test]
    fn egui_paste_replaces_selection_atomically() {
        let ctx = egui::Context::default();
        let mut draft = Draft::default();
        draft.bind(&ctx, Some(&peer(b"host")));
        let frame = |draft: &mut Draft, events| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| draft.draw(ui));
            });
        };
        let select_all = egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        frame(&mut draft, vec![]);
        ctx.memory_mut(|memory| memory.request_focus(editor_id()));
        frame(&mut draft, vec![egui::Event::Paste("first".into())]);
        assert!(draft.body.text == "first");
        let valid = egui::Event::Paste("second\nline".into());
        frame(&mut draft, vec![select_all.clone(), valid]);
        assert!(draft.body.text == "second\nline");
        let excess = egui::Event::Paste("x".repeat(MAX_DATAGRAM_BYTES + 1));
        frame(&mut draft, vec![select_all, excess]);
        assert!(draft.body.text == "second\nline");
        assert!(draft.warning.is_some());
    }

    #[test]
    fn exact_key_retains_draft_but_switch_or_close_resets_widget_history() {
        let ctx = egui::Context::default();
        let mut draft = Draft::default();
        let first = peer(b"first");
        draft.bind(&ctx, Some(&first));
        draft.body.insert_text("demo", 0);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| draft.draw(ui));
        });
        draft.bind(&ctx, Some(&first));
        assert!(draft.body.text == "demo");
        assert!(egui::text_edit::TextEditState::load(&ctx, editor_id()).is_some());
        draft.bind(&ctx, Some(&peer(b"other")));
        assert!(draft.body.text.is_empty());
        assert!(egui::text_edit::TextEditState::load(&ctx, editor_id()).is_none());
        draft.body.insert_text("another", 0);
        draft.bind(&ctx, None);
        draft.bind(&ctx, Some(&first));
        assert!(draft.body.text == "demo");
        draft.bind(&ctx, Some(&peer(b"other")));
        assert!(draft.body.text.is_empty());
    }

    #[test]
    fn switch_retains_exact_keys_and_rejections_but_never_an_undo_stack() {
        let ctx = egui::Context::default();
        let mut draft = Draft::default();
        let first = peer(b"host");
        let mut second = first.clone();
        second.interface_scope += 1;
        draft.bind(&ctx, Some(&first));
        draft.body.insert_text("one", 0);
        draft.warning = Some("rejected");
        draft.bind(&ctx, Some(&second));
        assert_eq!(draft.text_for(&second), Some(""));
        draft.body.insert_text("two", 0);
        draft.bind(&ctx, Some(&first));
        assert!(draft.text_for(&first).is_none());
        assert!(draft.body.text == "one");
        assert!(draft.has_text(&second));
        draft.retain_saved(|key| key == &first);
        assert!(!draft.has_text(&second));
        draft.bind(&ctx, Some(&second));
        draft.body.insert_text("new", 0);
        draft.clear_all();
        assert!(!draft.has_text(&first) && !draft.has_text(&second));
    }

    #[test]
    fn draft_limit_preserves_every_entry_and_releases_a_slot_after_submission() {
        let ctx = egui::Context::default();
        let mut draft = Draft::default();
        for n in 0..LIMIT {
            draft.bind(&ctx, Some(&peer(&[n as u8])));
            draft.body.insert_text("test", 0);
        }
        draft.park();
        assert_eq!(draft.saved.len(), LIMIT);
        let extra = peer(b"extra");
        draft.bind(&ctx, Some(&extra));
        assert_eq!(draft.saved.len(), LIMIT);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(!draft.draw(ui));
            });
        });
        assert!(egui::text_edit::TextEditState::load(&ctx, editor_id()).is_none());
        draft.bind(&ctx, Some(&peer(&[0])));
        assert!(draft.body.text == "test");
        draft.submitted(&ctx);
        draft.bind(&ctx, Some(&extra));
        assert_eq!(draft.saved.len(), LIMIT - 1);
        assert!(draft.body.text.is_empty());
    }
}
