//! Session-scoped display only. No logging or persistence of message bodies.
use eframe::egui;
use lanlink_core::ipc::ErrorCode;
use lanlink_core::ipc::text::TextAvailability;
use lanlink_core::ipc::text::events::{TextReceivedEvent, TextSendStatusEvent};
use lanlink_core::peer_table::PeerKey;
use lanlink_ipc::subscription::ReceiveError;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::thread;
use std::time::SystemTime;

mod outbox;
mod receive;
#[cfg(test)]
mod tests;

const MAILBOX: usize = 32;
const RECENT: usize = 64;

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
    outbox: outbox::Outbox,
    session: Option<u64>,
    recent: VecDeque<Incoming>,
    evicted: bool,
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

    pub fn reset(&mut self) {
        if let Some(worker) = &self.worker {
            worker.cancel.store(true, Ordering::Relaxed);
        }
        self.observed = None;
        self.outbox.reset();
        self.recent.clear();
        self.session = None;
        self.evicted = false;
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
                if self.recent.len() == RECENT {
                    self.recent.pop_front();
                    self.evicted = true;
                }
                self.recent.push_back(item);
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
            self.worker = None;
            self.reset();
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
        self.observed = status;
        if self.outbox.interrupted {
            ui.label("Previous send interrupted. Outcome unknown. No automatic resubmission.");
        }
        if self.stopping() {
            ui.label("Stopping text subscription...");
        } else if self.worker.is_some() {
            ui.horizontal_wrapped(|ui| {
                if self.session.is_some() {
                    let total = self.recent.len();
                    ui.label(format!("Subscribed · {total} messages in memory"));
                } else {
                    ui.label("Requesting text subscription...");
                }
                if ui.button("Stop and clear").clicked() {
                    self.reset();
                }
            });
            if self.evicted {
                ui.small(format!(
                    "Only the latest {RECENT} received messages are kept."
                ));
            }
        } else if let Some(observed @ (TextAvailability::Pending | TextAvailability::Active(_))) =
            status
        {
            ui.small("May activate plaintext messaging for all peers authorized by the daemon.");
            if ui.button("Start receiving").clicked() {
                self.start(move |stop, tx| receive::listen(observed, stop, tx));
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

    fn messages<'a>(&'a self, key: &'a PeerKey) -> impl Iterator<Item = &'a Incoming> {
        self.recent.iter().filter(move |m| &m.message.peer == key)
    }

    pub fn count(&self, key: &PeerKey) -> usize {
        self.messages(key).count()
    }

    pub fn draw(&self, ui: &mut egui::Ui, key: &PeerKey) {
        if self.session.is_none() {
            return;
        }
        let mut messages = self.messages(key).peekable();
        if messages.peek().is_none() {
            ui.small("No recent messages from this device.");
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt((
                "received",
                key.interface_scope,
                key.endpoint,
                &key.sender_name,
                &key.sender_host,
            ))
            .max_height(170.0)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                for item in messages {
                    ui.group(|ui| {
                        if let Ok(elapsed) = item.received.duration_since(SystemTime::UNIX_EPOCH) {
                            let seconds = elapsed.as_secs() % 86400;
                            ui.small(format!(
                                "Received {:02}:{:02}:{:02} UTC",
                                seconds / 3600,
                                seconds / 60 % 60,
                                seconds % 60
                            ));
                        }
                        ui.add(egui::Label::new(&item.message.body).wrap().selectable(true));
                    });
                }
            });
    }
}
