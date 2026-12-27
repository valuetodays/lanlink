//! UI-owned records, appended in observation order. Wall time is display only.
use super::outbox::Phase;
use super::{Incoming, RECENT};
use eframe::egui;
use lanlink_core::peer_table::PeerKey;
use std::cell::Cell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::SystemTime;
use time::{OffsetDateTime, UtcOffset};

#[cfg(test)]
mod tests;

fn timestamp(utc: OffsetDateTime, offset: Option<UtcOffset>) -> String {
    let (time, zone) = match offset.and_then(|value| utc.checked_to_offset(value)) {
        Some(local) => (local, ""),
        None => (utc, " UTC"),
    };
    format!(
        "{} {:02}:{:02}:{:02}{zone}",
        time.date(),
        time.hour(),
        time.minute(),
        time.second()
    )
}

fn stamp(at: SystemTime) -> String {
    let Ok(elapsed) = at.duration_since(SystemTime::UNIX_EPOCH) else {
        return "Time unavailable".into();
    };
    let Ok(utc) = OffsetDateTime::from_unix_timestamp_nanos(elapsed.as_nanos() as i128) else {
        return "Time unavailable".into();
    };
    timestamp(utc, UtcOffset::local_offset_at(utc).ok())
}

// The send worker never sees the history or this handle. Each attempt owns
// a new cell, so even identical messages cannot inherit another result.
enum Content {
    Received(Incoming),
    Sent {
        peer: PeerKey,
        body: String,
        phase: Rc<Cell<Phase>>,
    },
}

struct Row {
    stamp: String,
    unread: Cell<bool>,
    content: Content,
}

impl Row {
    fn peer(&self) -> &PeerKey {
        match &self.content {
            Content::Received(item) => &item.message.peer,
            Content::Sent { peer, .. } => peer,
        }
    }

    fn outgoing(&self) -> bool {
        matches!(self.content, Content::Sent { .. })
    }

    fn pinned(&self) -> bool {
        match &self.content {
            Content::Sent { phase, .. } => {
                matches!(phase.get(), Phase::Requesting | Phase::Accepted(_))
            }
            Content::Received(_) => false,
        }
    }

    fn draw(&self, ui: &mut egui::Ui) {
        let (side, role, body, status) = match &self.content {
            Content::Received(item) => (egui::Align::Min, "Received", &item.message.body, None),
            Content::Sent { body, phase, .. } => {
                (egui::Align::Max, "You", body, Some(phase.get().label()))
            }
        };
        let fill = if self.outgoing() {
            ui.visuals().faint_bg_color
        } else {
            ui.visuals().extreme_bg_color
        };
        let width = (ui.available_width() * 0.8 - 20.0).max(1.0);
        ui.with_layout(egui::Layout::top_down(side), |ui| {
            egui::Frame::new()
                .fill(fill)
                .corner_radius(8)
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.set_max_width(width);
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.small(format!("{role} · {}", self.stamp));
                        ui.add(egui::Label::new(body.as_str()).wrap().selectable(true));
                        if let Some(label) = status {
                            ui.small(label);
                        }
                    });
                });
        });
    }
}

#[derive(Default)]
pub(super) struct History {
    rows: VecDeque<Row>,
    pub(super) evicted: bool,
}

impl History {
    fn append(&mut self, row: Row) {
        let same = |old: &Row| old.outgoing() == row.outgoing();
        if self.rows.iter().filter(|old| same(old)).count() >= RECENT {
            // The global submission limit is smaller than the history limit.
            let Some(first) = self.rows.iter().position(|old| same(old) && !old.pinned()) else {
                return;
            };
            self.rows.remove(first);
            self.evicted = true;
        }
        self.rows.push_back(row);
    }

    pub(super) fn receive(&mut self, item: Incoming) {
        self.append(Row {
            stamp: stamp(item.received),
            unread: Cell::new(true),
            content: Content::Received(item),
        });
    }

    pub(super) fn send(&mut self, peer: &PeerKey, body: &str, phase: Rc<Cell<Phase>>) {
        self.append(Row {
            stamp: stamp(SystemTime::now()),
            unread: Cell::new(false),
            content: Content::Sent {
                peer: peer.clone(),
                body: body.to_owned(),
                phase,
            },
        });
    }

    pub(super) fn len(&self) -> usize {
        self.rows.len()
    }

    pub(super) fn received(&self) -> impl Iterator<Item = &Incoming> {
        self.rows.iter().filter_map(|row| match &row.content {
            Content::Received(item) => Some(item),
            Content::Sent { .. } => None,
        })
    }

    #[cfg(test)]
    pub(super) fn phases(&self) -> Vec<Phase> {
        self.rows
            .iter()
            .filter_map(|row| match &row.content {
                Content::Sent { phase, .. } => Some(phase.get()),
                Content::Received(_) => None,
            })
            .collect()
    }

    pub(super) fn unread(&self, key: &PeerKey) -> usize {
        self.rows
            .iter()
            .filter(|row| row.unread.get() && row.peer() == key)
            .count()
    }

    pub(super) fn draw(&self, ui: &mut egui::Ui, key: &PeerKey) {
        let mut messages = self.rows.iter().filter(|row| row.peer() == key).peekable();
        if messages.peek().is_none() {
            ui.small("No recent messages for this device.");
            return;
        }
        let area = egui::ScrollArea::vertical()
            .id_salt((
                "conversation",
                key.interface_scope,
                key.endpoint,
                &key.sender_name,
                &key.sender_host,
            ))
            .max_height(260.0)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                for row in messages {
                    row.draw(ui);
                }
            });

        let bottom = area.state.offset.y + area.inner_rect.height();
        if bottom + 1.0 >= area.content_size.y
            && ui.is_enabled()
            && ui.is_rect_visible(area.inner_rect)
            && ui.input(|input| input.focused)
        {
            for row in &self.rows {
                if row.peer() == key {
                    row.unread.set(false);
                }
            }
        }
    }
}
