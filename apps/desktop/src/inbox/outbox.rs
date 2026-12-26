//! One explicit submission at a time across all conversations.
use super::{Inbox, MAILBOX};
use crate::draft::Draft;
use eframe::egui;
use lanlink_core::ipc::ErrorCode;
use lanlink_core::ipc::text::events::TextSendStatusEvent;
use lanlink_core::ipc::text::{TextAvailability, TextSendRequest};
use lanlink_core::ipmsg_text::TextEncoding;
use lanlink_core::peer_table::PeerKey;
use lanlink_core::text_send::{MessageId, SEND_DEADLINE, SendStatus};
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::thread;
use std::time::Instant;

#[cfg(test)]
mod tests;

type Reply = Result<MessageId, ErrorCode>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Requesting,
    Accepted(MessageId),
    Terminal(SendStatus),
    Denied,
    Unknown,
    NotStarted,
}

impl Phase {
    fn label(self) -> &'static str {
        match self {
            Self::Requesting => "Requesting submission...",
            Self::Accepted(_) => "Accepted by daemon. Waiting for an ACK result.",
            Self::Terminal(SendStatus::AckMatched) => {
                "ACK matched. Identity, delivery and reading are unverified."
            }
            Self::Terminal(SendStatus::SentWithoutAck) => "Submitted locally without ACK.",
            Self::Terminal(SendStatus::LocalFailure) => "Local submission failed.",
            Self::Terminal(SendStatus::ExpiredUnsent) => "Expired before submission.",
            Self::Terminal(SendStatus::CancelledUnsent) => "Cancelled before submission.",
            Self::Denied => "Send denied. Check permissions and the active session.",
            Self::NotStarted => "Could not start the send worker.",
            Self::Unknown | Self::Terminal(_) => "Outcome unknown. No automatic resubmission.",
        }
    }
}

struct Attempt {
    peer: PeerKey,
    session: u64,
    body: String,
    phase: Phase,
    deadline: Instant,
}

#[derive(Default)]
pub(super) struct Outbox {
    last: Option<Attempt>,
    pending: Option<Receiver<Reply>>,
    // A terminal event can precede the reply on the other connection.
    early: VecDeque<TextSendStatusEvent>,
    pub(super) interrupted: bool,
}

impl Outbox {
    fn busy(&self) -> bool {
        self.pending.is_some()
            || self
                .last
                .as_ref()
                .is_some_and(|a| matches!(a.phase, Phase::Accepted(_)))
    }

    pub(super) fn reset(&mut self) {
        self.interrupted |= self.last.is_some() && self.busy();
        self.last = None;
        self.early.clear();
        // Keep the worker slot until the old reply is drained and discarded.
    }

    fn submit(
        &mut self,
        session: u64,
        peer: &PeerKey,
        body: &str,
        send: impl FnOnce(TextSendRequest) -> Reply + Send + 'static,
    ) -> bool {
        if self.busy() || session == 0 || body.trim().is_empty() {
            return false;
        }
        let request = TextSendRequest {
            session,
            peer: peer.clone(),
            encoding: TextEncoding::Utf8,
            body: body.to_owned(),
            request_ack: true,
        };
        let (tx, rx) = sync_channel(1);
        let started = thread::Builder::new()
            .name("desktop-text-send".to_owned())
            .spawn(move || {
                let _ = tx.send(send(request));
            })
            .is_ok();
        let phase = if started {
            self.pending = Some(rx);
            Phase::Requesting
        } else {
            Phase::NotStarted
        };
        self.interrupted = false;
        self.last = Some(Attempt {
            peer: peer.clone(),
            session,
            body: body.to_owned(),
            phase,
            deadline: Instant::now() + SEND_DEADLINE,
        });
        started
    }

    pub(super) fn event(&mut self, event: TextSendStatusEvent) {
        let Some(last) = &mut self.last else {
            return;
        };
        if event.id.session != last.session || !event.status.is_terminal() {
            return;
        }
        match last.phase {
            Phase::Requesting => {
                if self.early.len() == MAILBOX {
                    self.early.pop_front();
                }
                self.early.push_back(event);
            }
            Phase::Accepted(id) if id == event.id => last.phase = Phase::Terminal(event.status),
            _ => {}
        }
    }

    pub(super) fn poll(&mut self, now: Instant) {
        if let Some(rx) = &self.pending {
            let reply = match rx.try_recv() {
                Ok(reply) => reply,
                Err(TryRecvError::Disconnected) => Err(ErrorCode::Internal),
                Err(TryRecvError::Empty) => return,
            };
            self.pending = None;
            let Some(last) = &mut self.last else {
                return;
            };
            last.phase = match reply {
                Ok(id) if id.session == last.session && id.sequence != 0 => {
                    last.deadline = now + SEND_DEADLINE;
                    self.early
                        .iter()
                        .find(|event| event.id == id)
                        .map_or(Phase::Accepted(id), |event| Phase::Terminal(event.status))
                }
                Err(ErrorCode::AccessDenied) => Phase::Denied,
                _ => Phase::Unknown,
            };
            self.early.clear();
        }
        if let Some(last) = &mut self.last
            && matches!(last.phase, Phase::Accepted(_))
            && now >= last.deadline
        {
            last.phase = Phase::Unknown;
        }
    }

    fn draw(&self, ui: &mut egui::Ui, peer: &PeerKey) {
        if let Some(last) = &self.last
            && &last.peer == peer
        {
            ui.label(format!("Last send: {}", last.phase.label()));
            egui::ScrollArea::vertical()
                .id_salt("last-send")
                .max_height(72.0)
                .show(ui, |ui| {
                    ui.add(egui::Label::new(&last.body).wrap().selectable(true));
                });
        } else if self.busy() {
            ui.small("Waiting for the previous send.");
        }
    }
}

impl Inbox {
    fn send_session(&self, online: bool) -> Option<u64> {
        let session = self.session?;
        (online
            && self.observed == Some(TextAvailability::Active(session))
            && self.worker.is_some()
            && !self.stopping())
        .then_some(session)
    }

    pub fn compose(&mut self, ui: &mut egui::Ui, peer: &PeerKey, online: bool, draft: &mut Draft) {
        self.outbox.draw(ui, peer);
        let enter = draft.draw(ui);
        let Some(session) = self.send_session(online) else {
            ui.small("Send requires an online device and active subscription. Check messaging.");
            return;
        };
        ui.small("Plaintext UTF-8 with ACK. The daemon checks permission for this device.");
        let body = draft.text_for(peer).unwrap_or_default();
        let enabled = !self.outbox.busy() && !body.trim().is_empty();
        let clicked = ui.add_enabled(enabled, egui::Button::new("Send")).clicked();
        if enabled
            && (clicked || enter)
            && let Some(worker) = &self.worker
        {
            let cancel = worker.cancel.clone();
            if self.outbox.submit(session, peer, body, move |request| {
                if cancel.load(Ordering::Relaxed) {
                    return Err(ErrorCode::AccessDenied);
                }
                lanlink_ipc::text::send("desktop-send", request)
            }) {
                draft.submitted(ui.ctx());
            }
        }
    }
}
