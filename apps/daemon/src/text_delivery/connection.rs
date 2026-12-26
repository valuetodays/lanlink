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
        Endpoint::Bound(self, Duration::ZERO).release(session)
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
    pub(crate) fn release<T: Transport>(&mut self, mut session: Session<T>) -> io::Result<T> {
        session.release_text();
        self.with_hub(|hub, _| session.unsubscribe(hub))
    }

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
                        let response = TextOutcome::Success(subscription);
                        let ack = encode_subscribe_response(id, response)?;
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
    pub(crate) fn expired(&self) -> bool {
        self.deadline.is_some_and(|end| Instant::now() >= end)
    }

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

#[cfg(test)]
mod tests {
    use super::*;
    use lanlink_core::ipc::text::events::decode_text_event;
    use lanlink_core::ipc::text::subscription::decode_subscribe_response;
    use lanlink_core::ipc::text::{
        decode_candidate_response, decode_status_response, encode_text_request,
    };
    use lanlink_core::text_send::SendStatus;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    #[derive(Default)]
    struct Wire {
        input: VecDeque<u8>,
        output: Vec<u8>,
        limit: usize,
        fail: bool,
        eof: bool,
    }

    #[derive(Clone)]
    struct Fake(Rc<RefCell<Wire>>);

    impl Transport for Fake {
        const DRAIN: bool = false;

        fn poll_read(&mut self, bytes: &mut [u8]) -> io::Result<Option<usize>> {
            let mut wire = self.0.borrow_mut();
            if wire.input.is_empty() {
                return Ok(wire.eof.then_some(0));
            }
            let count = bytes.len().min(wire.input.len());
            for byte in &mut bytes[..count] {
                *byte = wire.input.pop_front().unwrap();
            }
            Ok(Some(count))
        }

        fn poll_write(&mut self, bytes: &[u8]) -> io::Result<Option<usize>> {
            let mut wire = self.0.borrow_mut();
            if wire.fail {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            let count = wire.limit.min(bytes.len());
            if count == 0 {
                return Ok(None);
            }
            wire.output.extend_from_slice(&bytes[..count]);
            Ok(Some(count))
        }
    }

    fn connection(command: TextCommand) -> (Session<Fake>, Fake) {
        let payload = encode_text_request("r", &command).unwrap();
        let mut input = VecDeque::from((payload.len() as u32).to_be_bytes());
        input.extend(payload);
        let fake = Fake(Rc::new(RefCell::new(Wire {
            input,
            limit: usize::MAX,
            ..Wire::default()
        })));
        (Session::new(fake.clone()), fake)
    }

    fn prepared() -> Arc<Mutex<State>> {
        let mut state = State::pending(Hub::default());
        state.observe_ready(Some(7)).unwrap();
        Arc::new(Mutex::new(state))
    }

    fn tick(session: &mut Session<Fake>, shared: &Arc<Mutex<State>>) -> io::Result<Progress> {
        session.poll_using(&mut Endpoint::Fixture(shared), &mut UsersOwner::default())
    }

    fn subscribe() -> (Session<Fake>, Fake) {
        connection(TextCommand::Subscribe { session: 7 })
    }

    fn publish(shared: &Arc<Mutex<State>>) {
        let id = MessageId {
            session: 7,
            sequence: 1,
        };
        let batch = TextBatch {
            received: Vec::new(),
            completed: vec![(id, SendStatus::AckMatched)],
        };
        lock(shared).unwrap().complete(batch).unwrap();
    }

    #[test]
    fn connection_probe_cancels_replied_first_before_activation() {
        for eof in [true, false] {
            let shared = prepared();
            let (mut session, wire) = subscribe();
            assert!(matches!(tick(&mut session, &shared), Ok(Progress::Pending)));
            assert!(lock(&shared).unwrap().first.as_ref().unwrap().replied);
            session.probe_text();
            assert!(lock(&shared).unwrap().first.is_some());
            if eof {
                wire.0.borrow_mut().eof = true;
            } else {
                wire.0.borrow_mut().input.push_back(1);
            }
            session.probe_text();
            assert_eq!(
                lock(&shared).unwrap().availability,
                TextAvailability::Closed
            );
            assert!(lock(&shared).unwrap().observe_ready(Some(7)).is_err());
            assert!(matches!(tick(&mut session, &shared), Ok(Progress::Close)));
        }
    }

    #[test]
    fn connection_query_and_stale_subscribe_never_claim_the_first_slot() {
        let shared = prepared();
        let (mut status, wire) = connection(TextCommand::Status);
        assert!(matches!(tick(&mut status, &shared), Ok(Progress::Close)));
        assert_eq!(
            decode_status_response(&wire.0.borrow().output[4..], "r").unwrap(),
            TextOutcome::Success(TextAvailability::Pending)
        );
        let (mut query, wire) = connection(TextCommand::Candidate);
        assert!(matches!(tick(&mut query, &shared), Ok(Progress::Close)));
        assert_eq!(
            decode_candidate_response(&wire.0.borrow().output[4..], "r").unwrap(),
            TextOutcome::Success(7)
        );
        let (mut stale, wire) = connection(TextCommand::Subscribe { session: 8 });
        assert!(matches!(tick(&mut stale, &shared), Ok(Progress::Close)));
        assert_eq!(
            decode_subscribe_response(&wire.0.borrow().output[4..], "r", 8).unwrap(),
            TextOutcome::Failure(ErrorCode::AccessDenied)
        );
        assert_eq!(lock(&shared).unwrap().candidate(), Ok(7));
    }

    #[test]
    fn connection_partial_reply_then_fresh_poll_then_typed_frame() {
        let shared = prepared();
        let (mut session, wire) = subscribe();
        wire.0.borrow_mut().limit = 3;
        assert!(matches!(tick(&mut session, &shared), Ok(Progress::Pending)));
        assert_eq!(wire.0.borrow().output.len(), 3);
        assert!(!lock(&shared).unwrap().observe_ready(Some(7)).unwrap());
        wire.0.borrow_mut().limit = usize::MAX;
        assert!(matches!(tick(&mut session, &shared), Ok(Progress::Pending)));
        let reply = std::mem::take(&mut wire.0.borrow_mut().output);
        let result = decode_subscribe_response(&reply[4..], "r", 7).unwrap();
        let TextOutcome::Success(accepted) = result else {
            panic!("expected subscription");
        };
        assert!(matches!(tick(&mut session, &shared), Ok(Progress::Pending)));
        assert!(wire.0.borrow().output.is_empty());
        assert!(lock(&shared).unwrap().observe_ready(Some(7)).unwrap());
        publish(&shared);
        assert!(matches!(tick(&mut session, &shared), Ok(Progress::Pending)));
        let frame = std::mem::take(&mut wire.0.borrow_mut().output);
        let event = decode_text_event(&frame[4..], accepted.subscription_id(), 7).unwrap();
        assert!(matches!(event.data, TextEventData::SendStatus(_)));
        drop(session);
        assert_eq!(
            lock(&shared).unwrap().availability,
            TextAvailability::Closed
        );
    }

    #[test]
    fn connection_failed_reply_eof_and_extra_input_cancel_reservations() {
        for fault in ["write", "eof", "extra"] {
            let shared = prepared();
            let (mut session, wire) = subscribe();
            wire.0.borrow_mut().limit = 1;
            assert!(matches!(tick(&mut session, &shared), Ok(Progress::Pending)));
            match fault {
                "eof" => wire.0.borrow_mut().eof = true,
                "extra" => wire.0.borrow_mut().input.push_back(1),
                _ => wire.0.borrow_mut().fail = true,
            }
            let result = tick(&mut session, &shared);
            if fault == "write" {
                assert!(result.is_err());
            } else {
                assert!(matches!(result, Ok(Progress::Close)));
            }
            assert_eq!(wire.0.borrow().output.len(), 1);
            let state = lock(&shared).unwrap();
            assert!(state.first.is_none());
            assert_eq!(state.availability, TextAvailability::Closed);
        }
    }

    #[test]
    fn connection_revocation_stops_an_incomplete_event_before_more_bytes() {
        let shared = prepared();
        let (mut session, wire) = subscribe();
        assert!(matches!(tick(&mut session, &shared), Ok(Progress::Pending)));
        assert!(lock(&shared).unwrap().observe_ready(Some(7)).unwrap());
        publish(&shared);
        wire.0.borrow_mut().output.clear();
        wire.0.borrow_mut().limit = 2;
        assert!(matches!(tick(&mut session, &shared), Ok(Progress::Pending)));
        lock(&shared).unwrap().close();
        assert!(matches!(tick(&mut session, &shared), Ok(Progress::Close)));
        assert_eq!(wire.0.borrow().output.len(), 2);
        assert!(lock(&shared).unwrap().writing.is_empty());
    }

    #[test]
    fn connection_idle_has_no_frame_deadline_but_partial_progress_never_extends_it() {
        let shared = prepared();
        let token = lock(&shared).unwrap().reserve(7).unwrap();
        lock(&shared).unwrap().confirm(token).unwrap();
        assert!(lock(&shared).unwrap().observe_ready(Some(7)).unwrap());
        let mut lease = Lease {
            state: Arc::clone(&shared),
            token,
            deadline: None,
        };
        let mut wire = Fake(Rc::new(RefCell::new(Wire::default())));
        lease.write(&mut wire).unwrap();
        assert!(lease.deadline.is_none());
        publish(&shared);
        lease.write(&mut wire).unwrap();
        let original = lease.deadline.unwrap();
        wire.0.borrow_mut().limit = 2;
        lease.write(&mut wire).unwrap();
        assert_eq!(lease.deadline, Some(original));
        lease.deadline = Some(Instant::now());
        assert_eq!(
            lease.write(&mut wire).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        assert_eq!(wire.0.borrow().output.len(), 2);
        drop(lease);
        assert!(lock(&shared).unwrap().writing.is_empty());
    }
}
