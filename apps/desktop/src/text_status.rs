//! One bounded read-only query per connection or explicit refresh.
use eframe::egui;
use lanlink_core::ipc::ErrorCode;
use lanlink_core::ipc::text::TextAvailability;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::thread;

type Reading = Result<TextAvailability, ErrorCode>;

#[derive(Default)]
pub struct TextStatus {
    pending: Option<Receiver<Reading>>,
    queued: bool,
    discard: bool,
    reading: Option<Reading>,
}

impl TextStatus {
    // Never use the previous daemon's answer after a reconnect. Keep its
    // worker slot occupied until it completes, even on repeated link changes.
    pub fn link_changed(&mut self, connected: bool) {
        self.reading = None;
        self.discard = self.pending.is_some();
        self.queued = connected;
    }

    pub fn poll(&mut self) {
        self.poll_with(|| lanlink_ipc::text::status("desktop-text-status"));
    }

    fn poll_with(&mut self, query: impl FnOnce() -> Reading + Send + 'static) {
        if let Some(rx) = &self.pending {
            let value = match rx.try_recv() {
                Ok(value) => value,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err(ErrorCode::Internal),
            };
            if !self.discard {
                self.reading = Some(value);
            }
            self.pending = None;
            self.discard = false;
        }
        if !std::mem::take(&mut self.queued) {
            return;
        }
        self.reading = None;
        let (tx, rx) = sync_channel(1);
        match thread::Builder::new()
            .name("desktop-text-status".to_owned())
            .spawn(move || {
                let _ = tx.send(query());
            }) {
            Ok(_) => self.pending = Some(rx),
            Err(_) => self.reading = Some(Err(ErrorCode::Internal)),
        }
    }

    pub fn observed(&self) -> Option<TextAvailability> {
        self.reading.and_then(Result::ok)
    }

    pub fn disabled(&self) -> bool {
        self.reading == Some(Ok(TextAvailability::Disabled))
    }

    fn label(&self) -> &'static str {
        use TextAvailability::{Active, Closed, Disabled, Pending};
        match self.reading {
            None if self.queued || self.pending.is_some() && !self.discard => {
                "Checking messaging..."
            }
            None => "Messaging status unavailable",
            Some(Ok(Disabled)) => "Messaging disabled (last check)",
            Some(Ok(Pending)) => "Messaging pending (last check)",
            Some(Ok(Active(_))) => "Daemon messaging active (last check)",
            Some(Ok(Closed)) => "Messaging session closed (last check)",
            Some(Err(ErrorCode::Timeout)) => "Messaging status timed out",
            Some(Err(ErrorCode::AccessDenied)) => "Messaging status access denied",
            Some(Err(_)) => "Messaging status check failed",
        }
    }

    pub fn draw(&mut self, ui: &mut egui::Ui, connected: bool) {
        ui.horizontal_wrapped(|ui| {
            ui.label(self.label());
            let enabled = connected && self.pending.is_none() && !self.queued;
            if ui
                .add_enabled(enabled, egui::Button::new("Check messaging"))
                .clicked()
            {
                self.reading = None;
                self.queued = true;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn reconnect_discards_old_answer_before_one_fresh_query() {
        let mut status = TextStatus::default();
        let (tx, rx) = sync_channel(1);
        status.link_changed(true);
        status.poll_with(move || rx.recv_timeout(Duration::from_secs(2)).unwrap());
        status.link_changed(false);
        assert_eq!(status.label(), "Messaging status unavailable");
        status.link_changed(true);
        status.link_changed(true);
        status.poll_with(|| panic!("concurrent worker"));
        tx.send(Ok(TextAvailability::Active(9))).unwrap();
        let end = Instant::now() + Duration::from_secs(3);
        while !status.disabled() {
            assert!(Instant::now() < end);
            assert!(status.reading.is_none());
            status.poll_with(|| Ok(TextAvailability::Disabled));
            thread::sleep(Duration::from_millis(5));
        }
        status.link_changed(false);
        assert!(!status.disabled());
        status.poll_with(|| panic!("offline query"));
        assert!(status.pending.is_none());
    }

    #[test]
    fn distinct_daemon_states_never_expose_epoch_or_claim_delivery() {
        use TextAvailability::{Active, Closed, Disabled, Pending};
        let mut labels = std::collections::BTreeSet::new();
        for reading in [
            Ok(Disabled),
            Ok(Pending),
            Ok(Active(123)),
            Ok(Closed),
            Err(ErrorCode::Timeout),
        ] {
            let status = TextStatus {
                reading: Some(reading),
                ..Default::default()
            };
            assert!(labels.insert(status.label()));
            assert!(!status.label().contains("123"));
            assert_eq!(status.disabled(), reading == Ok(Disabled));
        }
    }

    #[test]
    fn only_pending_and_active_checks_offer_explicit_reception() {
        use TextAvailability::{Active, Closed, Disabled, Pending};

        let ctx = egui::Context::default();
        let mut inbox = crate::inbox::Inbox::default();
        let mut status = TextStatus::default();
        let denied = Some(Err(ErrorCode::AccessDenied));
        let timeout = Some(Err(ErrorCode::Timeout));
        for (reading, expected, start) in [
            (None, "Messaging status unavailable", false),
            (Some(Ok(Disabled)), "Messaging disabled", false),
            (Some(Ok(Closed)), "Messaging session closed", false),
            (timeout, "Messaging status timed out", false),
            (denied, "Messaging status access denied", false),
            (Some(Ok(Pending)), "Messaging pending", true),
            (Some(Ok(Active(7))), "Daemon messaging active", true),
        ] {
            status.reading = reading;
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    status.draw(ui, true);
                    inbox.controls(ui, status.observed());
                });
            });
            let visible = |prefix: &str| {
                output.shapes.iter().any(|shape| match &shape.shape {
                    egui::Shape::Text(t) => t.galley.text().starts_with(prefix),
                    _ => false,
                })
            };
            assert!(visible(expected));
            assert!(visible("Check messaging"));
            assert_eq!(visible("Start receiving"), start);
            assert!(!visible("Stop and clear"));
            assert!(!status.queued && status.pending.is_none());
        }
    }
}
