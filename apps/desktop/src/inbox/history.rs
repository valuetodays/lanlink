//! UI-owned records, appended in observation order. Wall time is display only.
use super::outbox::Phase;
use super::{Incoming, RECENT};
use eframe::egui;
use lanlink_core::peer_table::PeerKey;
use std::cell::Cell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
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

// Preserve button identity across evictions, session resets and peer switches.
static NEXT_WIDGET: AtomicU64 = AtomicU64::new(0);

struct Row {
    widget: u64,
    notify: bool,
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

    fn draw(&self, ui: &mut egui::Ui) -> (Option<&str>, egui::Rect) {
        let mut body_rect = egui::Rect::NOTHING;
        let mut retry = false;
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
                        ui.horizontal_wrapped(|ui| {
                            ui.small(format!("{role} · {}", self.stamp));
                            if ui.small_button("Copy").clicked() {
                                ui.ctx().copy_text(body.clone());
                            }
                            if let Content::Sent { phase, .. } = &self.content
                                && phase.get().retryable()
                            {
                                retry = ui.small_button("Retry").clicked();
                            }
                        });
                        let label = egui::Label::new(body.as_str()).wrap().selectable(true);
                        body_rect = ui.add(label).rect;
                        let _status = status.map(|label| ui.small(label));
                        #[cfg(all(test, target_os = "linux"))]
                        if ui.is_rect_visible(body_rect)
                            && _status.as_ref().is_none_or(|s| ui.is_rect_visible(s.rect))
                        {
                            super::timing::record_visible(body, status);
                        }
                    });
                });
        });
        (retry.then_some(body.as_str()), body_rect)
    }
}

#[derive(Default)]
pub(super) struct History {
    #[cfg(test)]
    last_offset: Cell<f32>,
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

    pub(super) fn receive(&mut self, item: Incoming, notify: bool) {
        self.append(Row {
            widget: NEXT_WIDGET.fetch_add(1, Ordering::Relaxed),
            notify,
            stamp: stamp(item.received),
            unread: Cell::new(true),
            content: Content::Received(item),
        });
    }

    pub(super) fn send(&mut self, peer: &PeerKey, body: &str, phase: Rc<Cell<Phase>>) {
        self.append(Row {
            widget: NEXT_WIDGET.fetch_add(1, Ordering::Relaxed),
            notify: false,
            stamp: stamp(SystemTime::now()),
            unread: Cell::new(false),
            content: Content::Sent {
                peer: peer.clone(),
                body: body.to_owned(),
                phase,
            },
        });
    }

    // Consume the whole burst after drawing, including rows read in this frame.
    pub(super) fn take_alert(&mut self, enabled: bool) -> crate::toast::Alert {
        use crate::toast::Alert;
        let mut alert = Alert::Clear;
        for row in &mut self.rows {
            let fresh = std::mem::take(&mut row.notify);
            if enabled && row.unread.get() {
                if fresh {
                    alert = Alert::New;
                } else if alert == Alert::Clear {
                    alert = Alert::Keep;
                }
            }
        }
        alert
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

    fn send_phases(&self) -> impl Iterator<Item = Phase> {
        self.rows.iter().filter_map(|row| match &row.content {
            Content::Sent { phase, .. } => Some(phase.get()),
            Content::Received(_) => None,
        })
    }

    pub(super) fn has_unknown_send(&self) -> bool {
        self.send_phases().any(Phase::outcome_unknown)
    }

    #[cfg(test)]
    pub(super) fn phases(&self) -> Vec<Phase> {
        self.send_phases().collect()
    }

    pub(super) fn peers(&self) -> impl Iterator<Item = &PeerKey> {
        self.rows.iter().map(Row::peer)
    }

    pub(super) fn unread(&self, key: &PeerKey) -> usize {
        self.rows
            .iter()
            .filter(|row| row.unread.get() && row.peer() == key)
            .count()
    }

    pub(super) fn draw(&self, ui: &mut egui::Ui, key: &PeerKey) -> Option<&str> {
        let mut messages = self.rows.iter().filter(|row| row.peer() == key).peekable();
        if messages.peek().is_none() {
            ui.small("No recent messages for this device.");
            return None;
        }
        let scope = (
            key.interface_scope,
            key.endpoint,
            &key.sender_name,
            &key.sender_host,
        );
        let latest = ui
            .push_id(("latest", scope), |ui| {
                ui.horizontal(|ui| {
                    let clicked = ui.button("Latest").clicked();
                    let unread = self.unread(key);
                    if unread > 0 {
                        ui.label(format!("{unread} unread"));
                    }
                    clicked
                })
                .inner
            })
            .inner;
        let area = egui::ScrollArea::vertical()
            .id_salt(("conversation", scope))
            .max_height(260.0)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                let mut retry = None;
                let mut last_unread = None;
                for row in messages {
                    let (action, rect) = ui.push_id(row.widget, |ui| row.draw(ui)).inner;
                    if row.unread.get() {
                        last_unread = Some(rect);
                    }
                    if action.is_some() {
                        retry = action;
                    }
                }
                if latest {
                    ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                }
                // Sticky scrolling can update the offset after this layout pass.
                (retry, ui.min_rect().bottom(), last_unread)
            });

        #[cfg(test)]
        self.last_offset.set(area.state.offset.y);
        let (retry, last_bottom, last_unread) = area.inner;
        // An outgoing row can be last. Check the latest unread body, not
        // the bubble's padding, without changing conversation-level scrolling.
        let Some(rect) = last_unread else {
            return retry;
        };
        let visible = area.inner_rect.intersect(ui.clip_rect());
        let bottom = area.state.offset.y + area.inner_rect.height();
        if bottom + 1.0 >= area.content_size.y
            && visible.is_positive()
            && rect.left() < visible.right()
            && rect.right() > visible.left()
            && last_bottom > visible.top()
            && last_bottom <= visible.bottom() + 1.0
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
        retry
    }
}
