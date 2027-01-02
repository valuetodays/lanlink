//! Serialize IPC submissions while tracking several independent ACK deadlines.
use super::history::History;
use super::{Inbox, MAILBOX};
use crate::draft::Draft;
use eframe::egui;
use lanlink_core::ipc::ErrorCode;
use lanlink_core::ipc::text::events::TextSendStatusEvent;
use lanlink_core::ipc::text::{TextAvailability, TextSendRequest};
use lanlink_core::ipmsg_text::TextEncoding;
use lanlink_core::peer_table::PeerKey;
use lanlink_core::text_send::{MessageId, SEND_DEADLINE, SendStatus};
use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::thread;
use std::time::Instant;

#[cfg(test)]
mod recipient;
#[cfg(test)]
mod tests;

type Reply = Result<MessageId, ErrorCode>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Requesting,
    Accepted(MessageId),
    Terminal(SendStatus),
    Denied,
    Limited,
    Unknown,
    NotStarted,
}

impl Phase {
    pub(super) fn outcome_unknown(self) -> bool {
        self == Self::Unknown || self == Self::Terminal(SendStatus::OutcomeUnknown)
    }

    pub(super) fn retryable(self) -> bool {
        match self {
            Self::Requesting | Self::Accepted(_) => false,
            Self::Denied | Self::Limited | Self::Unknown | Self::NotStarted => true,
            Self::Terminal(status) => {
                status.is_terminal()
                    && !matches!(status, SendStatus::AckMatched | SendStatus::SentWithoutAck)
            }
        }
    }

    pub(super) fn label(self) -> &'static str {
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
            Self::Limited => "Send refused: resource limit reached. Try again later.",
            Self::NotStarted => "Could not start the send worker.",
            Self::Unknown | Self::Terminal(_) => "Outcome unknown. No automatic resubmission.",
        }
    }
}

const IN_FLIGHT: usize = 8;

struct Waiting {
    phase: Rc<Cell<Phase>>,
    deadline: Instant,
}

#[derive(Default)]
pub(super) struct Outbox {
    pending: Option<Receiver<Reply>>,
    requesting: Option<(u64, Rc<Cell<Phase>>)>,
    waiting: BTreeMap<MessageId, Waiting>,
    // One request at a time, so accepted sequences must strictly increase.
    sequence: u64,
    early: VecDeque<TextSendStatusEvent>,
    pub(super) interrupted: bool,
}

impl Outbox {
    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn sequence(&self) -> u64 {
        self.sequence
    }

    fn busy(&self) -> bool {
        self.pending.is_some() || self.waiting.len() >= IN_FLIGHT
    }

    pub(super) fn reset(&mut self) {
        self.interrupted |= self.requesting.is_some() || !self.waiting.is_empty();
        self.requesting = None;
        self.waiting.clear();
        self.sequence = 0;
        self.early.clear();
        // Drain the old worker before permitting another submission.
    }

    pub(super) fn submit(
        &mut self,
        history: &mut History,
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
                let result = tx.send(send(request));
                #[cfg(all(test, target_os = "linux"))]
                {
                    use super::timing::wake::{Source, delivered};
                    delivered(Some(Source::Reply), result.is_ok());
                }
                let _ = result;
            })
            .is_ok();
        let phase = if started {
            self.pending = Some(rx);
            Phase::Requesting
        } else {
            Phase::NotStarted
        };
        self.interrupted = false;
        let phase = Rc::new(Cell::new(phase));
        history.send(peer, body, Rc::clone(&phase));
        if started {
            self.requesting = Some((session, phase));
        }
        started
    }

    pub(super) fn event(&mut self, event: TextSendStatusEvent) {
        if !event.status.is_terminal() {
            return;
        }
        if let Some(waiting) = self.waiting.remove(&event.id) {
            waiting.phase.set(Phase::Terminal(event.status));
        } else if let Some((session, _)) = &self.requesting
            && *session == event.id.session
            && event.id.sequence > self.sequence
        {
            if self.early.len() == MAILBOX {
                self.early.pop_front();
            }
            self.early.push_back(event);
        }
    }

    pub(super) fn poll(&mut self, now: Instant) {
        // Expiration must not depend on the next request completing.
        self.waiting.retain(|_, waiting| {
            if now >= waiting.deadline {
                waiting.phase.set(Phase::Unknown);
                return false;
            }
            true
        });
        let Some(rx) = &self.pending else {
            return;
        };
        let reply = match rx.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Disconnected) => Err(ErrorCode::Internal),
            Err(TryRecvError::Empty) => return,
        };
        self.pending = None;
        let Some((session, phase)) = self.requesting.take() else {
            return;
        };
        match reply {
            Ok(id) if id.session == session && id.sequence > self.sequence => {
                self.sequence = id.sequence;
                if let Some(event) = self.early.iter().find(|event| event.id == id) {
                    phase.set(Phase::Terminal(event.status));
                } else {
                    phase.set(Phase::Accepted(id));
                    let deadline = now + SEND_DEADLINE;
                    self.waiting.insert(id, Waiting { phase, deadline });
                }
            }
            Err(ErrorCode::AccessDenied) => phase.set(Phase::Denied),
            Err(ErrorCode::ResourceLimit) => phase.set(Phase::Limited),
            _ => phase.set(Phase::Unknown),
        }
        self.early.clear();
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

    fn subscription_hint(&self) -> &'static str {
        use TextAvailability::{Active, Closed, Disabled, Pending};
        if self.stopping() {
            return "Stopping text subscription. Check messaging when it ends.";
        }
        match self.observed {
            None => "Messaging status unavailable. Use Check messaging.",
            Some(Disabled) => "Messaging disabled. Discovery alone does not enable text.",
            Some(Closed) => "Messaging closed. A new authorized session is required.",
            Some(Active(_) | Pending) if self.worker.is_none() => {
                "Not subscribed. Review permissions before choosing Start receiving."
            }
            Some(Active(_) | Pending) if self.session.is_none() => {
                "Waiting for the text subscription."
            }
            Some(Active(_) | Pending) => "Session not confirmed. Use Check messaging.",
        }
    }

    fn compose_intent(
        &mut self,
        ui: &mut egui::Ui,
        peer: &PeerKey,
        online: bool,
        draft: &mut Draft,
    ) -> Option<u64> {
        if self.outbox.waiting.len() >= IN_FLIGHT {
            ui.small("Send limit reached. Your draft is kept.");
        } else if self.outbox.requesting.is_some() {
            ui.small("Submitting to the daemon...");
        } else if self.outbox.pending.is_some() {
            ui.small("Waiting for the previous send worker to finish.");
        }
        // A press belongs to one recipient and one confirmation mode.
        // The text editor keeps its explicit ID and resets on Draft::bind.
        let target = (
            peer.interface_scope,
            peer.endpoint,
            &peer.sender_name,
            &peer.sender_host,
            self.session,
            draft.retrying(),
        );
        let editor = ui.push_id(("draft", target), |ui| draft.draw(ui));
        let enter = editor.inner;
        #[cfg(test)]
        if enter {
            self.enter_intents += 1;
        }
        let Some(session) = self.send_session(online) else {
            if online {
                ui.small(self.subscription_hint());
            } else {
                ui.small("Wait for rediscovery, then check messaging and permissions.");
            }
            return None;
        };
        if draft.retrying() {
            ui.small("Plaintext UTF-8 with ACK. Only Send again confirms a retry.");
        } else {
            ui.small("Enter to send. Plaintext UTF-8 with ACK. The daemon checks permission.");
        }
        let body = draft.text_for(peer).unwrap_or_default();
        let enabled = !self.outbox.busy() && !body.trim().is_empty();
        let label = if draft.retrying() {
            "Send again"
        } else {
            "Send"
        };
        let button = egui::Button::new(label);
        let submit = ui.push_id((label, target), |ui| ui.add_enabled(enabled, button));
        (enabled && (submit.inner.clicked() || enter)).then_some(session)
    }

    pub fn compose(&mut self, ui: &mut egui::Ui, peer: &PeerKey, online: bool, draft: &mut Draft) {
        if let Some(session) = self.compose_intent(ui, peer, online, draft)
            && let Some(body) = draft.text_for(peer)
            && let Some(worker) = &self.worker
        {
            let cancel = worker.cancel.clone();
            let send = move |request| {
                if cancel.load(Ordering::Relaxed) {
                    return Err(ErrorCode::AccessDenied);
                }
                #[cfg(all(test, target_os = "linux"))]
                {
                    super::timing::mark(1);
                    let reply = lanlink_ipc::text::send("desktop-send", request);
                    super::timing::mark(2);
                    reply
                }
                #[cfg(not(all(test, target_os = "linux")))]
                lanlink_ipc::text::send("desktop-send", request)
            };
            #[cfg(all(test, target_os = "linux"))]
            super::timing::mark(0);
            if self
                .outbox
                .submit(&mut self.history, session, peer, body, send)
            {
                draft.submitted(ui.ctx());
            }
        }
    }
}
