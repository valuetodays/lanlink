//! Connection-scoped text operations. A lease never outlives its connection.
use super::*;
use crate::session::{Progress, Session, Transport, UsersOwner};
use lanlink_core::ipc::FRAME_BUDGET;
use lanlink_core::ipc::text::subscription::{TextSubscription, encode_subscribe_response};
use lanlink_core::ipc::text::{
    TextCommand, TextOutcome, TextRequest, encode_candidate_response, encode_send_response,
    encode_status_response,
};
use std::time::Instant;

impl TextOwner {
    /// Use after owner polling, on an authenticated connection only. Network
    /// time comes from the same clock as the discovery poll.
    pub fn poll_connection<T: Transport>(
        &mut self,
        now: Duration,
        session: &mut Session<T>,
        users: &mut UsersOwner,
    ) -> io::Result<Progress> {
        let mut endpoint = Endpoint::Bound(self, now);
        session.poll_using(&mut endpoint, users)
    }

    pub fn release_connection<T: Transport>(&mut self, session: Session<T>) -> io::Result<T> {
        // Release any lease before borrowing the Hub for ordinary cleanup.
        let mut session = session;
        session.release_text();
        self.with_hub(|hub| session.unsubscribe(hub))
    }
}

pub(crate) enum Endpoint<'a> {
    Ordinary(&'a mut Hub, Option<&'a PeerTable>),
    Bound(&'a mut TextOwner, Duration),
    #[cfg(test)]
    Fixture(&'a Arc<Mutex<State>>),
}

fn outcome<T>(value: Result<T, ErrorCode>) -> TextOutcome<T> {
    match value {
        Ok(value) => TextOutcome::Success(value),
        Err(code) => TextOutcome::Failure(code),
    }
}

impl Endpoint<'_> {
    pub(crate) fn peers(&self) -> Option<&PeerTable> {
        match self {
            Self::Ordinary(_, peers) => *peers,
            Self::Bound(owner, _) => owner.peers(),
            #[cfg(test)]
            Self::Fixture(_) => None,
        }
    }

    pub(crate) fn with_hub<T>(
        &mut self,
        f: impl FnOnce(&mut Hub, Option<&PeerTable>) -> T,
    ) -> io::Result<T> {
        match self {
            Self::Ordinary(hub, peers) => Ok(f(hub, *peers)),
            Self::Bound(owner, _) => Ok(f(&mut owner.state()?.hub, owner.peers())),
            #[cfg(test)]
            Self::Fixture(state) => Ok(f(&mut state.lock().unwrap().hub, None)),
        }
    }

    fn shared(&self) -> Option<&Arc<Mutex<State>>> {
        match self {
            Self::Ordinary(..) => None,
            Self::Bound(owner, _) => Some(&owner.state),
            #[cfg(test)]
            Self::Fixture(state) => Some(state),
        }
    }

    pub(crate) fn dispatch(
        &mut self,
        request: TextRequest,
    ) -> io::Result<(Vec<u8>, Option<Lease>)> {
        let id = &request.request_id;
        let denied = ErrorCode::AccessDenied;
        let response = match request.command {
            TextCommand::Status => {
                let availability = match self.shared() {
                    Some(shared) => lock(shared)?.availability,
                    None => TextAvailability::Disabled,
                };
                encode_status_response(id, TextOutcome::Success(availability))?
            }
            TextCommand::Candidate => {
                let result = match self.shared() {
                    Some(shared) => lock(shared)?.candidate(),
                    None => Err(denied),
                };
                encode_candidate_response(id, outcome(result))?
            }
            TextCommand::Send(send) => {
                // Never hold the delivery guard during authorization refresh.
                let result = match self {
                    Self::Bound(owner, now) => owner.queue(*now, &send),
                    _ => Err(denied),
                };
                encode_send_response(id, outcome(result))?
            }
            TextCommand::Subscribe { session } => {
                let reserved = match self.shared() {
                    Some(shared) => {
                        let token = lock(shared)?.reserve(session);
                        token.map(|token| Lease {
                            state: Arc::clone(shared),
                            token,
                            deadline: None,
                        })
                    }
                    None => Err(denied),
                };
                match reserved {
                    Ok(lease) => {
                        let subscription = TextSubscription::new(lease.token.wire_id(), session)?;
                        let ack = encode_subscribe_response(id, TextOutcome::Success(subscription))?;
                        return Ok((ack, Some(lease)));
                    }
                    Err(code) => encode_subscribe_response(id, TextOutcome::Failure(code))?,
                }
            }
        };
        Ok((response, None))
    }
}

fn lock(state: &Mutex<State>) -> io::Result<MutexGuard<'_, State>> {
    state
        .try_lock()
        .map_err(|_| io::Error::other("text connection state unavailable"))
}

pub(crate) struct Lease {
    state: Arc<Mutex<State>>,
    token: TextSubscriptionId,
    deadline: Option<Instant>,
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .disconnect(self.token);
    }
}

impl Lease {
    pub(crate) fn valid(&self, endpoint: &Endpoint<'_>) -> io::Result<bool> {
        if !endpoint
            .shared()
            .is_some_and(|s| Arc::ptr_eq(s, &self.state))
        {
            return Ok(false);
        }
        let state = lock(&self.state)?;
        Ok(state.hub.is_text_reserved(self.token)
            || state.hub.is_live_text_subscription(self.token))
    }

    pub(crate) fn confirm(&self) -> io::Result<()> {
        lock(&self.state)?
            .confirm(self.token)
            .map_err(|_| io::Error::other("text subscription confirmation failed"))
    }

    pub(crate) fn write<T: Transport>(&mut self, stream: &mut T) -> io::Result<()> {
        let mut state = lock(&self.state)?;
        if state.hub.is_text_reserved(self.token) {
            // First reply written, still awaiting a fresh owner poll.
            return Ok(());
        }
        let deadline = &mut self.deadline;
        state.write(self.token, |remaining| {
            let end = *deadline.get_or_insert_with(|| Instant::now() + FRAME_BUDGET);
            if Instant::now() >= end {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let written = stream.poll_write(remaining)?;
            if Instant::now() >= end {
                return Err(io::ErrorKind::TimedOut.into());
            }
            if written == Some(remaining.len()) {
                *deadline = None;
            }
            Ok(written)
        })
    }
}
