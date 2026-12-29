//! Shared nonblocking connection state; at most one incomplete frame per direction.
use crate::control;
#[cfg(all(test, target_os = "linux"))]
use crate::snapshot_tests::timeline;
use crate::text_delivery::connection::{Endpoint, Lease};
use lanlink_core::ipc::subscription::{SubscribeOutcome, encode_ack};
use lanlink_core::ipc::users::{UsersOutcome, encode_response as encode_users_response};
use lanlink_core::ipc::users_snapshot::{encode_complete, encode_page};
use lanlink_core::ipc::{self, ErrorCode, Outcome, State};
use lanlink_core::peer_snapshot::{PeerSnapshot, SnapshotSequence};
use lanlink_core::peer_table::PeerTable;
use lanlink_core::subscriptions::{Hub, SubscriptionId};
use std::io;
use std::rc::{Rc, Weak};
use std::time::Instant;

pub enum Progress {
    Pending,
    Close,
    Stop,
}

enum After {
    Close,
    Stop,
    Subscribe,
    Text,
    UsersNext,
}

enum Phase {
    Closed,
    #[cfg(any(test, all(target_os = "linux", lanlink_ci_snapshot_queue)))]
    Waiting {
        ticket: Rc<()>,
        cutoff: Option<Instant>,
        id: String,
        deadline: Instant,
    },
    Read {
        bytes: Vec<u8>,
        used: usize,
        header: bool,
        deadline: Instant,
    },
    Write {
        bytes: Vec<u8>,
        used: usize,
        deadline: Instant,
        after: After,
    },
    Subscribe,
    Text,
    UsersNext,
    Drain {
        deadline: Instant,
        stop: bool,
    },
}

pub trait Transport {
    // Named pipes discard buffered data on disconnect; wait for client closure
    // after a final reply, bounded by the existing absolute frame deadline.
    const DRAIN: bool;
    fn poll_read(&mut self, buffer: &mut [u8]) -> io::Result<Option<usize>>;
    fn poll_write(&mut self, buffer: &[u8]) -> io::Result<Option<usize>>;
}

pub struct Session<T> {
    stream: T,
    phase: Phase,
    subscription: Option<(SubscriptionId, String)>,
    // Only text subscribers allocate a lease. Keep ordinary Windows pipe
    // slots compact, including the reserved control connection.
    text: Option<Box<Lease>>,
    users: Option<SnapshotStream>,
}

/// Instance-wide snapshot sequence and lease, not a mutable peer table.
/// The caller borrows the authoritative discovery table for each poll.
#[derive(Default)]
pub struct UsersOwner {
    sequence: SnapshotSequence,
    active: Weak<()>,
    #[cfg(any(test, all(target_os = "linux", lanlink_ci_snapshot_queue)))]
    waiting: std::collections::VecDeque<Weak<()>>,
    #[cfg(test)]
    queue: bool,
    #[cfg(test)]
    short: bool,
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) single_page: bool,
}

impl UsersOwner {
    #[cfg(all(test, target_os = "linux"))]
    pub fn enable_fixture_queue(&mut self, short: bool) {
        self.short = short;
        self.queue = true;
    }

    #[cfg(all(test, target_os = "linux"))]
    pub fn fixture_depth(&self) -> usize {
        self.waiting
            .iter()
            .filter(|ticket| ticket.strong_count() != 0)
            .count()
    }

    #[cfg(test)]
    pub fn fixture_active(&self) -> bool {
        self.active.strong_count() != 0
    }

    #[cfg(any(test, all(target_os = "linux", lanlink_ci_snapshot_queue)))]
    fn compact(&mut self) {
        self.waiting.retain(|ticket| ticket.strong_count() != 0);
    }

    #[cfg(any(test, all(target_os = "linux", lanlink_ci_snapshot_queue)))]
    fn cutoff(&self, now: Instant, deadline: Instant) -> Option<Instant> {
        use std::time::Duration;

        #[cfg(test)]
        let short = self.short;
        #[cfg(not(test))]
        let short = cfg!(lanlink_ci_snapshot_short);
        if !short {
            return None;
        }
        let reserve = Duration::from_millis(500);
        let latest = deadline.checked_sub(reserve).unwrap_or(now);
        Some(latest.min(now + Duration::from_millis(800)))
    }

    #[cfg(any(test, all(target_os = "linux", lanlink_ci_snapshot_queue)))]
    fn busy(id: &str, deadline: Instant) -> io::Result<Phase> {
        let busy = UsersOutcome::Failure(ErrorCode::ResourceLimit);
        let response = encode_users_response(id, busy)?;
        Ok(output(response, deadline, After::Close))
    }

    #[cfg(any(test, all(target_os = "linux", lanlink_ci_snapshot_queue)))]
    fn defer(&mut self, id: &str, deadline: Instant) -> io::Result<Option<Phase>> {
        #[cfg(test)]
        if !self.queue {
            return Ok(None);
        }
        self.compact();
        if self.active.strong_count() == 0 && self.waiting.is_empty() {
            return Ok(None);
        }
        let now = Instant::now();
        let cutoff = self.cutoff(now, deadline);
        if self.waiting.len() >= 4 || cutoff.is_some_and(|end| now >= end) {
            return Self::busy(id, deadline).map(Some);
        }
        let ticket = Rc::new(());
        self.waiting.push_back(Rc::downgrade(&ticket));
        #[cfg(all(test, target_os = "linux"))]
        if let Some(end) = cutoff {
            timeline::at("base", now);
            timeline::at("queued", Instant::now());
            timeline::at("soft", end);
        }
        Ok(Some(Phase::Waiting {
            ticket,
            cutoff,
            id: id.to_owned(),
            deadline,
        }))
    }

    fn begin(
        &mut self,
        request_id: String,
        frame_deadline: Instant,
        peers: Option<&PeerTable>,
    ) -> Result<Option<SnapshotStream>, ErrorCode> {
        let Some(table) = peers else {
            return Ok(None);
        };
        if self.active.strong_count() != 0 {
            return Err(ErrorCode::ResourceLimit);
        }
        #[cfg(all(test, target_os = "linux"))]
        timeline::at("capture", Instant::now());
        let snapshot = self
            .sequence
            .capture(table)
            .map_err(|_| ErrorCode::Internal)?;
        #[cfg(all(test, target_os = "linux"))]
        timeline::at("built", Instant::now());
        let lease = Rc::new(());
        self.active = Rc::downgrade(&lease);
        Ok(Some(SnapshotStream {
            snapshot,
            request_id,
            next_offset: Some(0),
            deadline: frame_deadline + (lanlink_ipc::users::QUERY_BUDGET - ipc::FRAME_BUDGET),
            _lease: lease,
        }))
    }
}

/// Synthetic authoritative source, compiled only in test harnesses.
#[cfg(test)]
#[derive(Default)]
pub struct PeerFixture {
    table: Option<PeerTable>,
}

#[cfg(test)]
impl PeerFixture {
    pub fn install(&mut self, table: PeerTable) {
        self.table = Some(table);
    }

    pub fn peers(&self) -> Option<&PeerTable> {
        self.table.as_ref()
    }
}

/// No shared snapshot cache or queued pages. The session owns its one frozen
/// copy and lease until it is removed, including the named-pipe drain state.
struct SnapshotStream {
    snapshot: PeerSnapshot,
    request_id: String,
    next_offset: Option<usize>,
    deadline: Instant,
    _lease: Rc<()>,
}

impl SnapshotStream {
    fn next(&mut self, deadline: Instant) -> io::Result<Phase> {
        if let Some(offset) = self.next_offset {
            let page = self
                .snapshot
                .page(offset)
                .map_err(|_| io::Error::other("invalid snapshot page"))?;
            let payload = encode_page(&self.request_id, &page)?;
            self.next_offset = page.next_offset();
            Ok(output(payload, deadline, After::UsersNext))
        } else {
            let payload =
                encode_complete(&self.request_id, self.snapshot.id(), self.snapshot.total())?;
            Ok(output(payload, deadline, After::Close))
        }
    }
}

fn output(payload: Vec<u8>, deadline: Instant, after: After) -> Phase {
    let mut bytes = Vec::with_capacity(4 + payload.len());
    bytes.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&payload);
    Phase::Write {
        bytes,
        used: 0,
        deadline,
        after,
    }
}

impl<T: Transport> Session<T> {
    pub fn new(stream: T) -> Self {
        Self {
            stream,
            phase: Phase::Read {
                bytes: vec![0; 4],
                used: 0,
                header: true,
                deadline: Instant::now() + ipc::FRAME_BUDGET,
            },
            subscription: None,
            text: None,
            users: None,
        }
    }

    pub fn unsubscribe(self, hub: &mut Hub) -> T {
        if let Some((id, _)) = self.subscription {
            hub.unsubscribe(id);
        }
        self.stream
    }

    fn handle_request(
        &mut self,
        request: ipc::Request,
        deadline: Instant,
        hub: &mut Hub,
        users: &mut UsersOwner,
        peers: Option<&PeerTable>,
    ) -> io::Result<()> {
        if request.method == "subscribe" {
            let (outcome, after) = match hub.subscribe() {
                Ok(id) => {
                    let wire_id = id.wire_id();
                    self.subscription = Some((id, request.request_id.clone()));
                    (SubscribeOutcome::Accepted(wire_id), After::Subscribe)
                }
                Err(error) => (SubscribeOutcome::Failure(error), After::Close),
            };
            self.phase = output(encode_ack(&request.request_id, outcome)?, deadline, after);
        } else if request.method == "users" {
            #[cfg(all(test, target_os = "linux"))]
            timeline::decoded(deadline);
            #[cfg(any(test, all(target_os = "linux", lanlink_ci_snapshot_queue)))]
            if peers.is_some()
                && let Some(phase) = users.defer(&request.request_id, deadline)?
            {
                self.phase = phase;
                return Ok(());
            }
            self.start_snapshot(&request.request_id, deadline, users, peers)?;
        } else {
            let outcome = control::outcome(&request.method);
            let after = if outcome == Outcome::Success(State::Stopping) {
                After::Stop
            } else {
                After::Close
            };
            self.phase = output(
                ipc::encode_response(&request.request_id, outcome)?,
                deadline,
                after,
            );
        }
        Ok(())
    }

    fn start_snapshot(
        &mut self,
        id: &str,
        deadline: Instant,
        users: &mut UsersOwner,
        peers: Option<&PeerTable>,
    ) -> io::Result<()> {
        let outcome = match users.begin(id.to_owned(), deadline, peers) {
            Ok(Some(mut stream)) => {
                self.phase = stream.next(deadline)?;
                self.users = Some(stream);
                return Ok(());
            }
            Ok(None) => UsersOutcome::Disabled,
            Err(code) => UsersOutcome::Failure(code),
        };
        self.phase = output(encode_users_response(id, outcome)?, deadline, After::Close);
        Ok(())
    }

    pub fn poll(
        &mut self,
        hub: &mut Hub,
        users: &mut UsersOwner,
        peers: Option<&PeerTable>,
    ) -> io::Result<Progress> {
        self.poll_using(&mut Endpoint::Ordinary(hub, peers), users)
    }

    pub(crate) fn release_text(&mut self) {
        self.text = None;
    }

    // Before advancing Network, discard any text consumer whose transport
    // has already failed. Never read a new request or flush a reply here.
    pub(crate) fn probe_text(&mut self) {
        let Some(lease) = &self.text else {
            return;
        };
        let expired = match self.phase {
            Phase::Write { deadline, .. } => Instant::now() >= deadline,
            Phase::Text => lease.expired(),
            _ => true,
        };
        if expired || !matches!(self.stream.poll_read(&mut [0; 1]), Ok(None)) {
            self.release_text();
            self.phase = Phase::Closed;
        }
    }

    pub(crate) fn poll_using(
        &mut self,
        endpoint: &mut Endpoint<'_>,
        users: &mut UsersOwner,
    ) -> io::Result<Progress> {
        let result = self.poll_inner(endpoint, users);
        // A second data page only after a complete first write. Completion
        // stays on its own tick. Re-enter all disconnect and deadline checks.
        #[cfg(all(target_os = "linux", not(lanlink_ci_single_page)))]
        let result = {
            #[cfg(test)]
            let enabled = !users.single_page;
            #[cfg(not(test))]
            let enabled = true;
            if enabled
                && matches!(result, Ok(Progress::Pending))
                && matches!(self.phase, Phase::UsersNext)
                && self.users.as_ref().is_some_and(|s| s.next_offset.is_some())
            {
                self.poll_inner(endpoint, users)
            } else {
                result
            }
        };
        if !matches!(result, Ok(Progress::Pending)) {
            self.release_text();
        }
        result
    }

    fn poll_inner(
        &mut self,
        endpoint: &mut Endpoint<'_>,
        users: &mut UsersOwner,
    ) -> io::Result<Progress> {
        if let Some(lease) = &self.text
            && !lease.valid(endpoint)?
        {
            return Ok(Progress::Close);
        }
        // A revoked subscriber must not flush a previously popped frame.
        if let Some((id, _)) = &self.subscription
            && !endpoint.with_hub(|hub, _| hub.is_subscribed(*id))?
        {
            return Ok(Progress::Close);
        }
        // Revocation invalidates an unfinished snapshot. A completed reply
        // already handed to the transport may still be draining.
        if self.users.is_some()
            && endpoint.peers().is_none()
            && !matches!(self.phase, Phase::Drain { .. })
        {
            return Ok(Progress::Close);
        }
        // Streaming sessions are receive-only after their one request. EOF (including
        // half-close), extra bytes and I/O failure terminate only this client.
        if (self.subscription.is_some() || self.text.is_some() || self.users.is_some())
            && !matches!(self.phase, Phase::Drain { .. })
        {
            let mut extra = [0; 1];
            if self.stream.poll_read(&mut extra)?.is_some() {
                return Ok(Progress::Close);
            }
        }
        // Bounded state transitions: header, body, response, or one event.
        // Never wait for readiness or drain an entire queue in this call.
        for _ in 0..4 {
            match &mut self.phase {
                Phase::Closed => return Ok(Progress::Close),
                Phase::Read {
                    bytes,
                    used,
                    header,
                    deadline,
                } => {
                    if Instant::now() >= *deadline {
                        return Ok(Progress::Close);
                    }
                    match self.stream.poll_read(&mut bytes[*used..])? {
                        None => return Ok(Progress::Pending),
                        Some(0) => return Ok(Progress::Close),
                        Some(count) => *used += count,
                    }
                    if Instant::now() >= *deadline {
                        return Ok(Progress::Close);
                    }
                    if *used < bytes.len() {
                        return Ok(Progress::Pending);
                    }
                    if *header {
                        let length = u32::from_be_bytes(
                            bytes.as_slice().try_into().map_err(io::Error::other)?,
                        ) as usize;
                        if length == 0 || length > ipc::MAX_FRAME {
                            return Ok(Progress::Close);
                        }
                        *bytes = vec![0; length];
                        *used = 0;
                        *header = false;
                    } else {
                        let deadline = *deadline;
                        match ipc::decode_daemon_request(bytes)? {
                            ipc::DaemonRequest::Control(request) => {
                                endpoint.with_hub(|hub, peers| {
                                    self.handle_request(request, deadline, hub, users, peers)
                                })??;
                            }
                            ipc::DaemonRequest::Text(request) => {
                                if Instant::now() >= deadline {
                                    return Ok(Progress::Close);
                                }
                                let (response, lease) = endpoint.dispatch(request)?;
                                let after = if lease.is_some() {
                                    After::Text
                                } else {
                                    After::Close
                                };
                                self.text = lease.map(Box::new);
                                self.phase = output(response, deadline, after);
                            }
                        }
                    }
                }
                Phase::Write {
                    bytes,
                    used,
                    deadline,
                    after,
                } => {
                    if Instant::now() >= *deadline {
                        return Ok(Progress::Close);
                    }
                    match self.stream.poll_write(&bytes[*used..])? {
                        None => return Ok(Progress::Pending),
                        Some(0) => return Ok(Progress::Close),
                        Some(count) => *used += count,
                    }
                    if Instant::now() >= *deadline {
                        return Ok(Progress::Close);
                    }
                    if *used < bytes.len() {
                        return Ok(Progress::Pending);
                    }
                    #[cfg(all(test, target_os = "linux"))]
                    timeline::written(*deadline);
                    match after {
                        After::Close | After::Stop if T::DRAIN => {
                            self.phase = Phase::Drain {
                                deadline: *deadline,
                                stop: matches!(after, After::Stop),
                            };
                        }
                        After::Close => return Ok(Progress::Close),
                        After::Stop => return Ok(Progress::Stop),
                        After::Subscribe => self.phase = Phase::Subscribe,
                        After::Text => {
                            if self.stream.poll_read(&mut [0; 1])?.is_some()
                                || Instant::now() >= *deadline
                            {
                                return Ok(Progress::Close);
                            }
                            self.text
                                .as_ref()
                                .ok_or_else(|| io::Error::other("missing text lease"))?
                                .confirm()?;
                            self.phase = Phase::Text;
                        }
                        After::UsersNext => self.phase = Phase::UsersNext,
                    }
                    return Ok(Progress::Pending);
                }
                Phase::Drain { deadline, stop } => {
                    let mut extra = [0; 1];
                    if Instant::now() >= *deadline
                        || !matches!(self.stream.poll_read(&mut extra), Ok(None))
                    {
                        return Ok(if *stop {
                            Progress::Stop
                        } else {
                            Progress::Close
                        });
                    }
                    return Ok(Progress::Pending);
                }
                Phase::Text => {
                    self.text
                        .as_mut()
                        .ok_or_else(|| io::Error::other("missing text stream"))?
                        .write(&mut self.stream)?;
                    return Ok(Progress::Pending);
                }
                #[cfg(any(test, all(target_os = "linux", lanlink_ci_snapshot_queue)))]
                Phase::Waiting {
                    ticket,
                    cutoff,
                    id,
                    deadline,
                } => {
                    let Some(table) = endpoint.peers() else {
                        return Ok(Progress::Close);
                    };
                    if Instant::now() >= *deadline {
                        return Ok(Progress::Close);
                    }
                    if self.stream.poll_read(&mut [0; 1])?.is_some() {
                        return Ok(Progress::Close);
                    }
                    let check = Instant::now();
                    #[cfg(all(test, target_os = "linux"))]
                    {
                        let state = if users.fixture_active() {
                            "held"
                        } else {
                            "idle"
                        };
                        timeline::at(state, check);
                    }
                    if cutoff.is_some_and(|end| check >= end) {
                        self.phase = UsersOwner::busy(id, *deadline)?;
                        #[cfg(all(test, target_os = "linux"))]
                        timeline::at("busy", Instant::now());
                        continue;
                    }
                    users.compact();
                    let first = users.waiting.front().and_then(Weak::upgrade);
                    if users.active.strong_count() != 0
                        || !first.is_some_and(|head| Rc::ptr_eq(&head, ticket))
                    {
                        return Ok(Progress::Pending);
                    }
                    #[cfg(all(test, target_os = "linux"))]
                    timeline::at("head", Instant::now());
                    users.waiting.pop_front();
                    let id = std::mem::take(id);
                    let deadline = *deadline;
                    self.start_snapshot(&id, deadline, users, Some(table))?;
                }
                Phase::UsersNext => {
                    let Some(stream) = &mut self.users else {
                        return Err(io::Error::other("missing snapshot stream"));
                    };
                    let now = Instant::now();
                    if now >= stream.deadline {
                        return Ok(Progress::Close);
                    }
                    self.phase = stream.next((now + ipc::FRAME_BUDGET).min(stream.deadline))?;
                }
                Phase::Subscribe => {
                    let Some((id, request_id)) = &self.subscription else {
                        return Err(io::Error::other("missing subscription"));
                    };
                    let deadline = Instant::now() + ipc::FRAME_BUDGET;
                    self.phase = match endpoint.with_hub(|hub, _| hub.pop(*id))? {
                        Ok(Some(payload)) => output(payload, deadline, After::Subscribe),
                        Ok(None) => return Ok(Progress::Pending),
                        Err(ErrorCode::SubscriptionOverflow) => output(
                            encode_ack(
                                request_id,
                                SubscribeOutcome::Failure(ErrorCode::SubscriptionOverflow),
                            )?,
                            deadline,
                            After::Close,
                        ),
                        Err(_) => return Err(io::Error::other("subscription unavailable")),
                    };
                }
            }
        }
        Ok(Progress::Pending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lanlink_core::ipc::text::{TextAvailability, TextCommand, TextOutcome};
    use lanlink_core::ipc::users_snapshot::{UsersRead, UsersReader};
    use lanlink_core::peer_table::{MAX_PEERS, PeerPolicy};
    use std::collections::VecDeque;
    use std::net::{Ipv4Addr, SocketAddrV4};
    use std::time::Duration;

    struct Fake<const DRAIN: bool> {
        input: VecDeque<u8>,
        output: Vec<u8>,
        closed: bool,
        blocked: bool,
        write_limit: usize,
    }

    impl<const DRAIN: bool> Fake<DRAIN> {
        fn request(method: &str) -> Self {
            let payload = ipc::encode_request("r", method).unwrap();
            Self::payload(payload)
        }

        fn payload(payload: Vec<u8>) -> Self {
            let mut input = (payload.len() as u32).to_be_bytes().to_vec();
            input.extend(payload);
            Self {
                input: input.into(),
                output: Vec::new(),
                closed: false,
                blocked: false,
                write_limit: 4096,
            }
        }
    }

    impl<const DRAIN: bool> Transport for Fake<DRAIN> {
        const DRAIN: bool = DRAIN;

        fn poll_read(&mut self, buffer: &mut [u8]) -> io::Result<Option<usize>> {
            if self.input.is_empty() {
                return Ok(self.closed.then_some(0));
            }
            let count = buffer.len().min(self.input.len());
            for byte in &mut buffer[..count] {
                *byte = self.input.pop_front().unwrap();
            }
            Ok(Some(count))
        }

        fn poll_write(&mut self, buffer: &[u8]) -> io::Result<Option<usize>> {
            if self.blocked {
                return Ok(None);
            }
            // Force fragmentation and require multiple owner ticks.
            let count = buffer.len().min(self.write_limit);
            self.output.extend_from_slice(&buffer[..count]);
            Ok(Some(count))
        }
    }

    fn table(total: usize) -> PeerTable {
        let mut table = PeerTable::new(PeerPolicy {
            capacity: MAX_PEERS,
            ..PeerPolicy::default()
        })
        .unwrap();
        let name = "a".repeat(255);
        let host = "b".repeat(255);
        let datagram = format!("1:1:{name}:{host}:1:");
        for index in 0..total {
            table
                .observe(
                    Duration::ZERO,
                    1,
                    SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), index as u16 + 1),
                    datagram.as_bytes(),
                )
                .unwrap();
        }
        table
    }

    fn finish<const DRAIN: bool>(
        session: &mut Session<Fake<DRAIN>>,
        hub: &mut Hub,
        owner: &mut UsersOwner,
        peers: Option<&PeerTable>,
    ) {
        for _ in 0..4096 {
            match session.poll(hub, owner, peers).unwrap() {
                Progress::Close => return,
                Progress::Pending => {
                    if DRAIN && matches!(session.phase, Phase::Drain { .. }) {
                        return;
                    }
                }
                Progress::Stop => panic!("unexpected stop"),
            }
        }
        panic!("session exceeded test poll budget");
    }

    fn read_all(mut bytes: &[u8]) -> UsersRead {
        let mut reader = UsersReader::new("r").unwrap();
        let mut result = UsersRead::Pending;
        while !bytes.is_empty() {
            let count = u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize;
            result = reader.push(&bytes[4..4 + count]).unwrap();
            bytes = &bytes[4 + count..];
        }
        result
    }

    #[test]
    fn default_snapshot_budget_and_partial_write() {
        let peers = table(65);
        let mut owner = UsersOwner::default();
        let mut hub = Hub::default();
        let mut session = Session::new(Fake::<false>::request("users"));
        session.stream.write_limit = 7;
        session.poll(&mut hub, &mut owner, Some(&peers)).unwrap();
        assert_eq!(session.stream.output.len(), 7);
        assert!(matches!(session.phase, Phase::Write { .. }));

        session.stream.write_limit = usize::MAX;
        session.poll(&mut hub, &mut owner, Some(&peers)).unwrap();
        let stream = session.users.as_ref().unwrap();
        let expected = match cfg!(target_os = "linux") {
            true => 64,
            false => 32,
        };
        assert_eq!(stream.next_offset, Some(expected));
        assert!(matches!(session.phase, Phase::UsersNext));
        drop(session);
        assert!(!owner.fixture_active());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn bounded_pages_preserve_tail_and_stop_on_backpressure() {
        let peers = table(65);
        for two_pages in [false, true] {
            let mut owner = UsersOwner {
                single_page: !two_pages,
                ..UsersOwner::default()
            };
            let mut hub = Hub::default();
            let mut session = Session::new(Fake::<false>::request("users"));
            session.stream.write_limit = usize::MAX;
            session.stream.blocked = true;
            session.poll(&mut hub, &mut owner, Some(&peers)).unwrap();
            assert!(session.stream.output.is_empty());
            assert!(owner.fixture_active());
            session.stream.blocked = false;
            let mut pages = 0;
            while pages < 3 {
                session.poll(&mut hub, &mut owner, Some(&peers)).unwrap();
                pages = (pages + 1 + usize::from(two_pages)).min(3);
                let mut bytes = session.stream.output.as_slice();
                for _ in 0..pages {
                    let len = u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize;
                    bytes = &bytes[4 + len..];
                }
                assert!(bytes.is_empty());
                assert!(matches!(session.phase, Phase::UsersNext));
            }
            finish(&mut session, &mut hub, &mut owner, Some(&peers));
            let stream = session.unsubscribe(&mut hub);
            assert!(matches!(read_all(&stream.output), UsersRead::Snapshot(_)));
            assert!(!owner.fixture_active());
        }
    }

    #[test]
    fn maximum_snapshot_frozen_across_ticks_and_empty_is_distinct() {
        for count in [0, MAX_PEERS] {
            let mut table = table(count);
            let mut owner = UsersOwner::default();
            let mut hub = Hub::default();
            let mut session = Session::new(Fake::<false>::request("users"));
            assert!(matches!(
                session.poll(&mut hub, &mut owner, Some(&table)).unwrap(),
                Progress::Pending
            ));
            table.forget_all();
            finish(&mut session, &mut hub, &mut owner, Some(&table));
            let stream = session.unsubscribe(&mut hub);
            let UsersRead::Snapshot(snapshot) = read_all(&stream.output) else {
                panic!("expected complete snapshot");
            };
            assert_eq!(snapshot.total(), count);
            assert_eq!(snapshot.id(), 1);
            for (index, row) in snapshot.rows().iter().enumerate() {
                assert_eq!(row.key.endpoint.port(), index as u16 + 1);
            }
            assert_eq!(owner.active.strong_count(), 0);
        }
    }

    #[test]
    fn busy_snapshot_does_not_block_status_and_drop_releases_lease() {
        let table = table(33);
        let mut owner = UsersOwner::default();
        let mut hub = Hub::default();
        let mut first = Session::new(Fake::<false>::request("users"));
        first.stream.blocked = true;
        assert!(matches!(
            first.poll(&mut hub, &mut owner, Some(&table)).unwrap(),
            Progress::Pending
        ));
        assert_eq!(owner.active.strong_count(), 1);
        let mut second = Session::new(Fake::<false>::request("users"));
        finish(&mut second, &mut hub, &mut owner, Some(&table));
        assert_eq!(
            read_all(&second.stream.output),
            UsersRead::Failure(ErrorCode::ResourceLimit)
        );

        let mut status = Session::new(Fake::<false>::request("status"));
        finish(&mut status, &mut hub, &mut owner, Some(&table));
        assert_eq!(
            ipc::decode_response(&status.stream.output[4..], "r").unwrap(),
            Outcome::Success(State::Running)
        );
        first.stream.closed = true;
        assert!(matches!(
            first.poll(&mut hub, &mut owner, Some(&table)).unwrap(),
            Progress::Close
        ));
        drop(first.unsubscribe(&mut hub));
        assert_eq!(owner.active.strong_count(), 0);
        let mut next = Session::new(Fake::<false>::request("users"));
        finish(&mut next, &mut hub, &mut owner, Some(&table));
        let UsersRead::Snapshot(snapshot) = read_all(&next.stream.output) else {
            panic!("expected recovered snapshot");
        };
        assert_eq!(snapshot.id(), 2);
    }

    fn waiting(hub: &mut Hub, owner: &mut UsersOwner, peers: &PeerTable) -> Session<Fake<false>> {
        let mut query = Session::new(Fake::request("users"));
        let Phase::Read { deadline, .. } = query.phase else {
            panic!("missing initial deadline");
        };
        let progress = query.poll(hub, owner, Some(peers)).unwrap();
        assert!(matches!(progress, Progress::Pending));
        assert!(matches!(query.phase, Phase::Waiting { deadline: end, .. } if end == deadline));
        query
    }

    fn expire_wait(phase: &mut Phase) -> Instant {
        match phase {
            Phase::Waiting {
                cutoff,
                deadline,
                ticket,
                id,
            } => {
                assert_eq!(id, "r");
                assert_eq!(Rc::strong_count(ticket), 1);
                *cutoff = Some(Instant::now());
                *deadline
            }
            _ => panic!("missing waiter"),
        }
    }

    #[test]
    fn short_wait_reserves_write_time_and_drops_ticket_before_flush() {
        let peers = table(1);
        let mut hub = Hub::default();
        let mut owner = UsersOwner {
            queue: true,
            short: true,
            ..UsersOwner::default()
        };
        let now = Instant::now();
        let ms = Duration::from_millis;
        assert_eq!(owner.cutoff(now, now + ms(600)), Some(now + ms(100)));
        assert_eq!(owner.cutoff(now, now + ms(5000)), Some(now + ms(800)));
        let held = owner.begin("held".into(), now, Some(&peers));
        let held = held.unwrap().unwrap();
        let late = owner.defer("late", now + ms(400)).unwrap();
        assert!(matches!(late, Some(Phase::Write { .. })));
        assert!(owner.waiting.is_empty());
        for blocked in [false, true] {
            let mut query = waiting(&mut hub, &mut owner, &peers);
            let original = expire_wait(&mut query.phase);
            query.stream.blocked = blocked;
            let progress = query.poll(&mut hub, &mut owner, Some(&peers)).unwrap();
            owner.compact();
            assert!(owner.waiting.is_empty());
            if blocked {
                assert!(matches!(progress, Progress::Pending));
                let Phase::Write { deadline, .. } = &mut query.phase else {
                    panic!("expected blocked refusal");
                };
                assert_eq!(*deadline, original);
                *deadline = Instant::now();
                query.stream.blocked = false;
                finish(&mut query, &mut hub, &mut owner, Some(&peers));
                assert!(query.stream.output.is_empty());
            } else {
                assert!(matches!(progress, Progress::Close));
                assert_eq!(
                    read_all(&query.stream.output),
                    UsersRead::Failure(ErrorCode::ResourceLimit)
                );
            }
        }
        let mut query = waiting(&mut hub, &mut owner, &peers);
        drop(held);
        expire_wait(&mut query.phase);
        finish(&mut query, &mut hub, &mut owner, Some(&peers));
        assert!(!owner.fixture_active());
        assert_eq!(
            read_all(&query.stream.output),
            UsersRead::Failure(ErrorCode::ResourceLimit)
        );
    }

    #[test]
    fn bounded_fifo_skips_cancelled_tickets_and_captures_at_service() {
        let mut peers = table(33);
        let mut hub = Hub::default();
        let mut owner = UsersOwner {
            queue: true,
            ..UsersOwner::default()
        };
        let held = owner.begin("held".into(), Instant::now(), Some(&peers));
        let held = held.unwrap().unwrap();
        let head = waiting(&mut hub, &mut owner, &peers);
        let mut next = waiting(&mut hub, &mut owner, &peers);
        let mut later = waiting(&mut hub, &mut owner, &peers);
        let tail = waiting(&mut hub, &mut owner, &peers);
        let mut full = Session::new(Fake::<false>::request("users"));
        finish(&mut full, &mut hub, &mut owner, Some(&peers));
        assert_eq!(
            read_all(&full.stream.output),
            UsersRead::Failure(ErrorCode::ResourceLimit)
        );
        let mut status = Session::new(Fake::<false>::request("status"));
        finish(&mut status, &mut hub, &mut owner, Some(&peers));
        assert_eq!(
            ipc::decode_response(&status.stream.output[4..], "r").unwrap(),
            Outcome::Success(State::Running)
        );
        drop((held, head, tail));
        peers.forget_all();
        let last = waiting(&mut hub, &mut owner, &peers);
        let progress = later.poll(&mut hub, &mut owner, Some(&peers)).unwrap();
        assert!(matches!(progress, Progress::Pending));
        assert!(!owner.fixture_active());
        finish(&mut next, &mut hub, &mut owner, Some(&peers));
        let UsersRead::Snapshot(snapshot) = read_all(&next.stream.output) else {
            panic!("expected current snapshot");
        };
        assert_eq!((snapshot.id(), snapshot.total()), (2, 0));
        drop(next);
        finish(&mut later, &mut hub, &mut owner, Some(&peers));
        let UsersRead::Snapshot(snapshot) = read_all(&later.stream.output) else {
            panic!("expected next snapshot");
        };
        assert_eq!(snapshot.id(), 3);
        drop((later, last));
        owner.compact();
        assert!(owner.waiting.is_empty() && !owner.fixture_active());
    }

    #[test]
    fn abandoned_waiter_never_takes_the_free_snapshot() {
        let peers = table(1);
        let mut hub = Hub::default();
        let mut owner = UsersOwner {
            queue: true,
            ..UsersOwner::default()
        };
        for reason in 0..4 {
            let held = owner.begin("held".into(), Instant::now(), Some(&peers));
            let held = held.unwrap().unwrap();
            let mut query = waiting(&mut hub, &mut owner, &peers);
            drop(held);
            let mut source = Some(&peers);
            match reason {
                0 => query.stream.closed = true,
                1 => query.stream.input.push_back(1),
                2 => source = None,
                _ => {
                    let Phase::Waiting { deadline, .. } = &mut query.phase else {
                        panic!("missing waiter");
                    };
                    *deadline = Instant::now();
                }
            }
            let progress = query.poll(&mut hub, &mut owner, source).unwrap();
            assert!(matches!(progress, Progress::Close));
            assert!(query.unsubscribe(&mut hub).output.is_empty());
            owner.compact();
            assert!(owner.waiting.is_empty() && !owner.fixture_active());
        }
    }

    #[test]
    fn absolute_deadline_and_unexpected_input_close_snapshot() {
        for extra_input in [false, true] {
            let table = table(33);
            let mut owner = UsersOwner::default();
            let mut hub = Hub::default();
            let mut session = Session::new(Fake::<false>::request("users"));
            session.stream.blocked = true;
            assert!(matches!(
                session.poll(&mut hub, &mut owner, Some(&table)).unwrap(),
                Progress::Pending
            ));
            if extra_input {
                session.stream.input.push_back(1);
            } else {
                // Force expiration without sleeping or modifying the clock.
                let Phase::Write { deadline, .. } = &mut session.phase else {
                    panic!("expected blocked frame");
                };
                *deadline = Instant::now();
            }
            assert!(matches!(
                session.poll(&mut hub, &mut owner, Some(&table)).unwrap(),
                Progress::Close
            ));
            drop(session.unsubscribe(&mut hub));
            assert_eq!(owner.active.strong_count(), 0);
        }
        let table = table(0);
        let mut owner = UsersOwner::default();
        let mut hub = Hub::default();
        let mut session = Session::new(Fake::<false>::request("users"));
        assert!(matches!(
            session.poll(&mut hub, &mut owner, Some(&table)).unwrap(),
            Progress::Pending
        ));
        assert!(matches!(session.phase, Phase::UsersNext));
        session.users.as_mut().unwrap().deadline = Instant::now();
        assert!(matches!(
            session.poll(&mut hub, &mut owner, Some(&table)).unwrap(),
            Progress::Close
        ));
        assert_eq!(read_all(&session.stream.output), UsersRead::Pending);
        drop(session.unsubscribe(&mut hub));
        assert_eq!(owner.active.strong_count(), 0);
    }

    #[test]
    fn revoked_subscription_does_not_flush_inflight_frame() {
        let mut hub = Hub::default();
        let mut owner = UsersOwner::default();
        let mut session = Session::new(Fake::<false>::request("subscribe"));
        assert!(matches!(
            session.poll(&mut hub, &mut owner, None).unwrap(),
            Progress::Pending
        ));
        let ack_bytes = session.stream.output.len();
        assert!(ack_bytes > 0);
        hub.publish_fixture("old").unwrap();
        session.stream.blocked = true;
        assert!(matches!(
            session.poll(&mut hub, &mut owner, None).unwrap(),
            Progress::Pending
        ));
        assert!(matches!(session.phase, Phase::Write { .. }));
        hub.invalidate_subscriptions();
        session.stream.blocked = false;
        assert!(matches!(
            session.poll(&mut hub, &mut owner, None).unwrap(),
            Progress::Close
        ));
        assert_eq!(session.stream.output.len(), ack_bytes);
        drop(session.unsubscribe(&mut hub));
    }

    #[test]
    fn revoked_source_closes_partial_snapshot_and_releases_lease() {
        let table = table(0);
        let mut owner = UsersOwner::default();
        let mut hub = Hub::default();
        let mut session = Session::new(Fake::<false>::request("users"));
        assert!(matches!(
            session.poll(&mut hub, &mut owner, Some(&table)).unwrap(),
            Progress::Pending
        ));
        assert!(matches!(session.phase, Phase::UsersNext));
        assert_eq!(owner.active.strong_count(), 1);
        assert!(matches!(
            session.poll(&mut hub, &mut owner, None).unwrap(),
            Progress::Close
        ));
        let stream = session.unsubscribe(&mut hub);
        assert!(!stream.output.is_empty());
        assert_eq!(read_all(&stream.output), UsersRead::Pending);
        assert_eq!(owner.active.strong_count(), 0);

        let mut disabled = Session::new(Fake::<false>::request("users"));
        finish(&mut disabled, &mut hub, &mut owner, None);
        assert_eq!(read_all(&disabled.stream.output), UsersRead::Disabled);

        let mut recovered = Session::new(Fake::<false>::request("users"));
        finish(&mut recovered, &mut hub, &mut owner, Some(&table));
        let UsersRead::Snapshot(snapshot) = read_all(&recovered.stream.output) else {
            panic!("expected recovered snapshot");
        };
        assert_eq!(snapshot.id(), 2);
    }

    #[test]
    fn drain_retains_lease_until_close_and_disabled_preserves_reply() {
        let table = table(0);
        let mut owner = UsersOwner::default();
        let mut hub = Hub::default();
        let mut session = Session::new(Fake::<true>::request("users"));
        finish(&mut session, &mut hub, &mut owner, Some(&table));
        assert!(matches!(session.phase, Phase::Drain { .. }));
        assert_eq!(owner.active.strong_count(), 1);
        assert!(matches!(
            read_all(&session.stream.output),
            UsersRead::Snapshot(_)
        ));
        session.stream.closed = true;
        assert!(matches!(
            session.poll(&mut hub, &mut owner, Some(&table)).unwrap(),
            Progress::Close
        ));
        drop(session.unsubscribe(&mut hub));
        assert_eq!(owner.active.strong_count(), 0);
        let mut disabled = UsersOwner::default();
        let mut session = Session::new(Fake::<false>::request("users"));
        finish(&mut session, &mut hub, &mut disabled, None);
        assert_eq!(read_all(&session.stream.output), UsersRead::Disabled);
    }

    #[test]
    fn disabled_text_replies_do_not_consume_slots_or_change_deadlines() {
        use lanlink_core::ipc::text::subscription::decode_subscribe_response;
        use lanlink_core::ipc::text::{decode_status_response, encode_text_request};
        use lanlink_core::subscriptions::MAX_SUBSCRIPTIONS;
        let mut hub = Hub::default();
        let mut users = UsersOwner::default();
        for _ in 0..MAX_SUBSCRIPTIONS {
            hub.subscribe().unwrap();
        }
        let mut status = Session::new(Fake::<false>::request("text_status"));
        finish(&mut status, &mut hub, &mut users, None);
        assert_eq!(
            decode_status_response(&status.stream.output[4..], "r").unwrap(),
            TextOutcome::Success(TextAvailability::Disabled)
        );
        let command = TextCommand::Subscribe { session: 7 };
        let payload = encode_text_request("r", &command).unwrap();
        let mut session = Session::new(Fake::<true>::payload(payload));
        session.stream.blocked = true;
        let Phase::Read { deadline, .. } = session.phase else {
            panic!("missing read deadline");
        };
        assert!(matches!(
            session.poll(&mut hub, &mut users, None).unwrap(),
            Progress::Pending
        ));
        assert!(matches!(session.phase, Phase::Write { deadline: end, .. } if end == deadline));
        session.stream.blocked = false;
        finish(&mut session, &mut hub, &mut users, None);
        assert_eq!(
            decode_subscribe_response(&session.stream.output[4..], "r", 7).unwrap(),
            TextOutcome::Failure(ErrorCode::AccessDenied)
        );
        assert!(session.subscription.is_none());
        assert!(matches!(session.phase, Phase::Drain { .. }));
        assert_eq!(hub.subscribe(), Err(ErrorCode::ResourceLimit));
    }

    #[test]
    fn malformed_text_request_never_writes_or_transitions_to_stop() {
        let mut hub = Hub::default();
        let mut users = UsersOwner::default();
        for method in ["text_send", "text_subscribe"] {
            let mut session = Session::new(Fake::<false>::request(method));
            assert!(session.poll(&mut hub, &mut users, None).is_err());
            assert!(session.stream.output.is_empty());
            assert!(session.subscription.is_none());
        }
    }
}
