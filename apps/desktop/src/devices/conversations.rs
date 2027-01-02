//! Window-local navigation. Only the current complete observation can resolve a key.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

const RECENT_LIMIT: usize = 16;

impl DevicesPanel {
    pub(super) fn remember_current(&mut self) {
        let Some(key) = &self.conversation else {
            return;
        };
        if self.recent.last() == Some(key) {
            return;
        }
        self.recent.retain(|old| old != key);
        if self.recent.len() >= RECENT_LIMIT {
            self.recent.remove(0);
        }
        self.recent.push(key.clone());
    }

    pub(super) fn threads(&self) -> impl Iterator<Item = &SnapshotRow> {
        self.recent
            .iter()
            .chain(&self.conversation)
            .chain(self.draft.saved_keys())
            .chain(self.inbox.peers())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter_map(|key| self.row_for(key))
    }

    pub(super) fn hidden_activity(&self) -> (usize, usize) {
        let matches = self.list.matcher();
        let mut unread = 0;
        let mut drafts = 0;
        for row in self.threads().filter(|row| !matches(row)) {
            unread += self.inbox.unread(&row.key);
            drafts += usize::from(self.draft.has_text(&row.key));
        }
        (unread, drafts)
    }

    pub(super) fn next_unread(&self) -> Option<&PeerKey> {
        let current = self.conversation.as_ref()?;
        self.threads()
            .map(|row| &row.key)
            .filter(|key| *key != current && self.inbox.unread(key) > 0)
            .min_by_key(|key| (*key < current, *key))
    }

    pub(super) fn sidebar(&mut self, ui: &mut egui::Ui, height: f32) {
        let next = self.next_unread();
        let mut target = None;
        ui.horizontal(|ui| {
            ui.heading("Chats");
            let id = next.map(|key| {
                (
                    key.interface_scope,
                    key.endpoint,
                    &key.sender_name,
                    &key.sender_host,
                )
            });
            ui.push_id(("next_unread", id), |ui| {
                let button = egui::Button::new("Next unread");
                if ui.add_enabled(next.is_some(), button).clicked() {
                    target = next.cloned();
                }
            });
        });
        egui::ScrollArea::vertical()
            .id_salt("chat_list")
            .max_height(height)
            .show(ui, |ui| {
                let rows: Vec<_> = self.threads().collect();
                let mut counts = BTreeMap::new();
                for row in &rows {
                    *counts.entry(row.key.endpoint).or_insert(0) += 1;
                }
                for row in rows {
                    let key = &row.key;
                    let unread = self.inbox.unread(key);
                    let mut label = String::new();
                    if unread > 0 {
                        label.push_str(&format!("[{unread}] "));
                    }
                    if self.draft.has_text(key) {
                        label.push_str("[Draft] ");
                    }
                    if row.peer.state != PeerState::Online {
                        label.push_str(state_label(row.peer.state));
                        label.push(' ');
                    }
                    label.push_str(&format!("{}\n{}", row.display_name(), key.endpoint));
                    let shared = counts.get(&key.endpoint).is_some_and(|n| *n > 1);
                    let mode = if shared {
                        let host = row.display_host();
                        label.push_str(&format!("\nscope {} · {host}", key.interface_scope));
                        egui::TextWrapMode::Wrap
                    } else {
                        egui::TextWrapMode::Truncate
                    };
                    let selected = self.conversation.as_ref() == Some(key);
                    let id = (
                        key.interface_scope,
                        key.endpoint,
                        &key.sender_name,
                        &key.sender_host,
                    );
                    let response = ui.push_id(id, |ui| {
                        ui.style_mut().wrap_mode = Some(mode);
                        ui.selectable_label(selected, label)
                    });
                    if target.as_ref() == Some(key) {
                        response.inner.scroll_to_me(Some(egui::Align::Center));
                    }
                    let details = format!(
                        "{} @ {}\n{} / scope {}",
                        row.display_name(),
                        row.display_host(),
                        key.endpoint,
                        key.interface_scope
                    );
                    if response.inner.on_hover_text(details).clicked() && !selected {
                        target = Some(key.clone());
                    }
                }
            });
        if let Some(key) = target {
            self.clicks.cancel();
            self.selected = None;
            self.conversation = Some(key);
            self.draft.bind(ui.ctx(), self.conversation.as_ref());
            self.remember_current();
        }
    }

    pub(super) fn draw_threads(&mut self, ui: &mut egui::Ui) {
        if self.conversation_row().is_none() {
            ui.label("Refreshing device observation...");
            return;
        }
        self.remember_current();
        if ui.available_width() < 540.0 {
            self.sidebar(ui, 90.0);
            ui.separator();
            self.thread(ui);
        } else {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(180.0);
                    self.sidebar(ui, 320.0);
                });
                ui.vertical(|ui| self.thread(ui));
            });
        }
    }

    fn thread(&mut self, ui: &mut egui::Ui) {
        if let Some(row) = self.conversation_row() {
            ui.label("Unauthenticated observation; not a verified identity.");
            ui.label(format!("Name: {}", row.display_name()));
            ui.label(format!("Host: {}", row.display_host()));
            ui.label(format!("Endpoint: {}", row.key.endpoint));
            ui.label(format!("Interface scope: {}", row.key.interface_scope));
            ui.label(match row.peer.state {
                PeerState::Online => "Online. Discovery does not grant messaging permission.",
                PeerState::Stale => "Stale. No recent observation. Sending paused.",
                PeerState::Offline => "Offline. Exit announced. Sending paused.",
            });
            ui.separator();
            let key = row.key.clone();
            let online = row.peer.state == PeerState::Online;
            if let Some(body) = self.inbox.draw(ui, &key)
                && !self.draft.stage_retry(ui.ctx(), &key, body)
            {
                self.toast.show(ToastKind::DraftBusy, Instant::now());
            }
            self.inbox.compose(ui, &key, online, &mut self.draft);
        }
    }
}
