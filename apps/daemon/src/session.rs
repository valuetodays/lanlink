//! Shared nonblocking connection state; at most one incomplete frame per direction.
use crate::control;
use crate::snapshots::{SnapshotOwner, SnapshotStream};
use lanlink_core::ipc::subscription::{SubscribeOutcome, encode_ack};
use lanlink_core::ipc::{self, ErrorCode, Outcome, State};
use lanlink_core::subscriptions::{Hub, SubscriptionId};
use std::io;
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
    Snapshot,
}

enum Phase {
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
    SnapshotNext {
        deadline: Instant,
    },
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
    snapshot: Option<SnapshotStream>,
    query_deadline: Instant,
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
        let now = Instant::now();
        Self {
            stream,
            phase: Phase::Read {
                bytes: vec![0; 4],
                used: 0,
                header: true,
                deadline: now + ipc::FRAME_BUDGET,
            },
            subscription: None,
            snapshot: None,
            query_deadline: now + lanlink_ipc::users::QUERY_BUDGET,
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
        snapshots: &mut SnapshotOwner,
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
            let outcome = match snapshots.begin(request.request_id.clone()) {
                Ok(Some(stream)) => {
                    self.snapshot = Some(stream);
                    return self.next_snapshot_frame(deadline.min(self.query_deadline));
                }
                Ok(None) => ipc::users::UsersOutcome::Disabled,
                Err(code) => ipc::users::UsersOutcome::Failure(code),
            };
            let payload = ipc::users::encode_response(&request.request_id, outcome)?;
            self.phase = output(payload, deadline, After::Close);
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

    fn next_snapshot_frame(&mut self, deadline: Instant) -> io::Result<()> {
        let stream = self
            .snapshot
            .as_mut()
            .ok_or_else(|| io::Error::other("missing snapshot"))?;
        let (payload, complete) = stream.next_frame()?;
        self.phase = output(
            payload,
            deadline,
            if complete { After::Close } else { After::Snapshot },
        );
        Ok(())
    }

    pub fn poll(&mut self, hub: &mut Hub, snapshots: &mut SnapshotOwner) -> io::Result<Progress> {
        // A subscription is receive-only after its one request. EOF (including
        // half-close), extra bytes and I/O failure terminate only this client.
        if (self.subscription.is_some() || self.snapshot.is_some())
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
                        let request = ipc::decode_request(bytes)?;
                        let deadline = *deadline;
                        self.handle_request(request, deadline, hub, snapshots)?;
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
                        After::Snapshot => {
                            self.phase = Phase::SnapshotNext {
                                deadline: (Instant::now() + ipc::FRAME_BUDGET)
                                    .min(self.query_deadline),
                            };
                        }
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
                Phase::SnapshotNext { deadline } => {
                    if Instant::now() >= *deadline {
                        return Ok(Progress::Close);
                    }
                    let deadline = *deadline;
                    self.next_snapshot_frame(deadline)?;
                }
                Phase::Subscribe => {
                    let Some((id, request_id)) = &self.subscription else {
                        return Err(io::Error::other("missing subscription"));
                    };
                    let deadline = Instant::now() + ipc::FRAME_BUDGET;
                    self.phase = match hub.pop(*id) {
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
    use lanlink_core::ipc::users_snapshot::{UsersRead, UsersReader};
    use std::collections::VecDeque;

    #[derive(Default)]
    struct Memory {
        input: VecDeque<u8>,
        output: Vec<u8>,
        stalled: bool,
        closed: bool,
    }

    impl Transport for Memory {
        const DRAIN: bool = false;

        fn poll_read(&mut self, buffer: &mut [u8]) -> io::Result<Option<usize>> {
            if self.closed {
                return Ok(Some(0));
            }
            let count = buffer.len().min(self.input.len());
            if count == 0 {
                return Ok(None);
            }
            for byte in &mut buffer[..count] {
                *byte = self.input.pop_front().unwrap();
            }
            Ok(Some(count))
        }

        fn poll_write(&mut self, buffer: &[u8]) -> io::Result<Option<usize>> {
            if self.stalled {
                return Ok(None);
            }
            self.output.extend_from_slice(buffer);
            Ok(Some(buffer.len()))
        }
    }

    fn session(id: &str) -> Session<Memory> {
        let payload = ipc::encode_request(id, "users").unwrap();
        let mut wire = (payload.len() as u32).to_be_bytes().to_vec();
        wire.extend(payload);
        Session::new(Memory {
            input: wire.into(),
            ..Memory::default()
        })
    }

    fn finish(mut session: Session<Memory>, owner: &mut SnapshotOwner) -> UsersRead {
        let mut hub = Hub::default();
        for _ in 0..200 {
            if matches!(session.poll(&mut hub, owner).unwrap(), Progress::Close) {
                let wire = session.unsubscribe(&mut hub).output;
                let mut reader = UsersReader::new("r").unwrap();
                let mut offset = 0;
                let mut result = UsersRead::Pending;
                while offset < wire.len() {
                    let count = u32::from_be_bytes(
                        wire[offset..offset + 4].try_into().unwrap(),
                    ) as usize;
                    offset += 4;
                    result = reader.push(&wire[offset..offset + count]).unwrap();
                    offset += count;
                }
                return result;
            }
        }
        panic!("snapshot not finished");
    }

    #[test]
    fn disabled_busy_and_frozen_snapshot() {
        let mut owner = SnapshotOwner::default();
        assert_eq!(finish(session("r"), &mut owner), UsersRead::Disabled);
        owner.install(crate::snapshots::fixture_table(33));
        let mut first = session("r");
        let mut hub = Hub::default();
        assert!(matches!(
            first.poll(&mut hub, &mut owner).unwrap(),
            Progress::Pending
        ));
        assert!(owner.active());
        assert_eq!(
            finish(session("r"), &mut owner),
            UsersRead::Failure(ErrorCode::ResourceLimit)
        );
        owner.install(crate::snapshots::fixture_table(0));
        let UsersRead::Snapshot(snapshot) = finish(first, &mut owner) else {
            panic!("missing frozen snapshot");
        };
        assert_eq!(snapshot.total(), 33);
        assert!(!owner.active());
        let UsersRead::Snapshot(empty) = finish(session("r"), &mut owner) else {
            panic!("missing empty snapshot");
        };
        assert_eq!(empty.total(), 0);
        assert!(empty.id() > snapshot.id());
        assert!(!owner.active());
    }

    #[test]
    fn stalled_disconnect_timeout_and_extra_byte_release_lease() {
        let mut owner = SnapshotOwner::default();
        owner.install(crate::snapshots::fixture_table(33));
        let mut hub = Hub::default();
        for case in 0..3 {
            let mut first = session("r");
            first.stream.stalled = true;
            assert!(matches!(
                first.poll(&mut hub, &mut owner).unwrap(),
                Progress::Pending
            ));
            assert!(owner.active());
            match case {
                0 => first.stream.closed = true,
                1 => {
                    let Phase::Write { deadline, .. } = &mut first.phase else {
                        panic!("not writing");
                    };
                    *deadline = Instant::now();
                }
                _ => first.stream.input.push_back(1),
            }
            assert!(matches!(
                first.poll(&mut hub, &mut owner).unwrap(),
                Progress::Close
            ));
            drop(first.unsubscribe(&mut hub));
            assert!(!owner.active());
        }
        assert!(matches!(
            finish(session("r"), &mut owner),
            UsersRead::Snapshot(_)
        ));
    }
}
