//! Session-scoped display only. No logging or persistence of message bodies.
use eframe::egui;
use lanlink_core::ipc::ErrorCode;
use lanlink_core::ipc::text::TextAvailability;
use lanlink_core::ipc::text::events::{TextReceivedEvent, TextSendStatusEvent};
use lanlink_core::peer_table::PeerKey;
use lanlink_ipc::subscription::ReceiveError;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::thread;
use std::time::SystemTime;

mod history;
mod outbox;
mod receive;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(all(test, target_os = "linux"))]
mod timing;

const MAILBOX: usize = 32;
const RECENT: usize = 64;
const SESSION_MISMATCH: &str = "Desktop subscription does not match the daemon. Sending paused.";

struct Incoming {
    message: TextReceivedEvent,
    received: SystemTime,
}

enum Update {
    Accepted(u64),
    Status(TextSendStatusEvent),
    Message(Incoming),
}

struct Worker {
    cancel: Arc<AtomicBool>,
    updates: Receiver<Update>,
    // Separate so a full queue cannot suppress the terminal reason.
    ended: Receiver<ReceiveError>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub struct Inbox {
    worker: Option<Worker>,
    observed: Option<TextAvailability>,
    start_revision: u64,
    outbox: outbox::Outbox,
    session: Option<u64>,
    history: history::History,
    clear_drafts: bool,
    pub(crate) alerts: bool,
    #[cfg(test)]
    pub(crate) enter_intents: usize,
    error: Option<ReceiveError>,
}

impl Inbox {
    fn start(
        &mut self,
        run: impl FnOnce(&AtomicBool, &SyncSender<Update>) -> Result<(), ReceiveError> + Send + 'static,
    ) {
        if self.worker.is_some() {
            return;
        }
        self.reset();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&cancel);
        let (tx, updates) = sync_channel(MAILBOX);
        let (end, ended) = sync_channel(1);
        let result = thread::Builder::new()
            .name("desktop-text-receive".to_owned())
            .spawn(move || {
                let error = run(&stop, &tx).err().unwrap_or(ReceiveError::Disconnected);
                #[cfg(all(test, target_os = "linux"))]
                timing::ended(error);
                let _ = end.try_send(error);
            });
        if result.is_ok() {
            self.worker = Some(Worker {
                cancel,
                updates,
                ended,
            });
        } else {
            self.error = Some(ErrorCode::Internal.into());
        }
    }

    pub fn take_clear_drafts(&mut self) -> bool {
        std::mem::take(&mut self.clear_drafts)
    }

    pub fn reset(&mut self) {
        self.clear_drafts |= self.worker.is_some() || self.session.is_some();
        if let Some(worker) = &self.worker {
            worker.cancel.store(true, Ordering::Relaxed);
        }
        self.observed = None;
        // A reply or timeout can finish just before the subscription ends.
        // Keep only a warning when clearing the last evidence of an unknown send.
        self.outbox.interrupted |= self.history.has_unknown_send();
        self.outbox.reset();
        self.history = history::History::default();
        self.session = None;
        self.error = None;
    }

    fn stopping(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|w| w.cancel.load(Ordering::Relaxed))
    }

    fn apply(&mut self, item: Update) -> bool {
        match item {
            Update::Accepted(epoch) if epoch != 0 && self.session.is_none() => {
                self.session = Some(epoch);
            }
            Update::Status(event) if self.session == Some(event.id.session) => {
                self.outbox.event(event);
            }
            Update::Message(item) if self.session == Some(item.message.session) => {
                self.history.receive(item, self.alerts);
            }
            _ => return false,
        }
        true
    }

    // Called every frame. Terminal events take priority over buffered data.
    // Return true when the read-only daemon status should be refreshed.
    pub fn poll(&mut self) -> bool {
        self.outbox.poll(std::time::Instant::now());
        let Some(worker) = &self.worker else {
            return false;
        };
        let ended = match worker.ended.try_recv() {
            Ok(error) => Some(error),
            Err(TryRecvError::Disconnected) => Some(ErrorCode::Internal.into()),
            Err(TryRecvError::Empty) => None,
        };
        if let Some(reason) = ended {
            let error = self.error.or_else(|| (!self.stopping()).then_some(reason));
            self.reset();
            self.worker = None;
            self.error = error;
            return true;
        }
        if self.stopping() {
            return false;
        }
        let previous = self.session;
        for _ in 0..MAILBOX {
            let Some(item) = self.worker.as_ref().and_then(|w| w.updates.try_recv().ok()) else {
                break;
            };
            if !self.apply(item) {
                self.reset();
                self.error = Some(ErrorCode::InvalidFrame.into());
                return true;
            }
        }
        previous != self.session
    }

    pub fn controls(&mut self, ui: &mut egui::Ui, status: Option<TextAvailability>) {
        self.controls_with(ui, status, |inbox, observed| {
            inbox.start(move |stop, tx| receive::listen(observed, stop, tx));
        });
    }

    fn controls_with(
        &mut self,
        ui: &mut egui::Ui,
        status: Option<TextAvailability>,
        start: impl FnOnce(&mut Self, TextAvailability),
    ) {
        // A release must belong to the observation the user pressed on.
        // Clearing a reading also invalidates a later return to the same value.
        if self.observed != status {
            self.start_revision = self.start_revision.wrapping_add(1);
        }
        self.observed = status;
        if self.outbox.interrupted {
            ui.label("Send outcome unknown. No automatic retry. Resending may duplicate it.");
        }
        if self.stopping() {
            ui.label("Stopping text subscription...");
        } else if self.worker.is_some() {
            ui.horizontal_wrapped(|ui| {
                if let Some(local) = self.session {
                    if matches!(status, Some(TextAvailability::Active(id)) if id != local) {
                        ui.label(SESSION_MISMATCH);
                    } else {
                        let total = self.history.len();
                        ui.label(format!("Desktop subscribed · {total} messages in memory"));
                    }
                } else {
                    ui.label("Requesting text subscription...");
                }
                if ui.button("Stop and clear").clicked() {
                    self.reset();
                }
            });
            if self.history.evicted {
                ui.small(format!(
                    "Keeping up to {RECENT} received and {RECENT} outgoing messages."
                ));
            }
        } else if let Some(observed @ (TextAvailability::Pending | TextAvailability::Active(_))) =
            status
        {
            ui.label("Desktop is not subscribed.");
            ui.small("May activate plaintext messaging for all peers authorized by the daemon.");
            let id = ("start-receiving", self.start_revision);
            let response = ui.push_id(id, |ui| ui.button("Start receiving"));
            if response.inner.clicked() {
                start(self, observed);
            }
        }
        if let Some(error) = self.error {
            ui.label(match error {
                ReceiveError::Protocol(ErrorCode::SubscriptionOverflow) => {
                    "Inbox overflow. Subscription ended and messages were cleared."
                }
                ReceiveError::Protocol(ErrorCode::AccessDenied) => {
                    "Subscription denied. Check messaging before trying again."
                }
                ReceiveError::Protocol(ErrorCode::ResourceLimit) => "Subscription limit reached.",
                _ => "Text connection ended. Messages were cleared. No automatic retry.",
            });
        }
    }

    pub fn take_alert(&mut self) -> crate::toast::Alert {
        self.history.take_alert(self.alerts)
    }

    pub fn peers(&self) -> impl Iterator<Item = &PeerKey> {
        self.history.peers()
    }

    pub fn unread(&self, key: &PeerKey) -> usize {
        self.history.unread(key)
    }

    pub fn count(&self, key: &PeerKey) -> usize {
        self.history
            .received()
            .filter(|item| &item.message.peer == key)
            .count()
    }

    pub fn draw(&self, ui: &mut egui::Ui, key: &PeerKey) -> Option<&str> {
        self.session?;
        self.history.draw(ui, key)
    }
}
