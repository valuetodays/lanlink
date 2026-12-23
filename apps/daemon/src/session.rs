//! Linux nonblocking connection state; at most one incomplete frame per direction.
use crate::control;
use lanlink_core::ipc::subscription::{SubscribeOutcome, encode_ack};
use lanlink_core::ipc::{self, ErrorCode, Outcome, State};
use lanlink_core::subscriptions::{Hub, SubscriptionId};
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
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
}

pub struct Session {
    stream: UnixStream,
    phase: Phase,
    subscription: Option<(SubscriptionId, String)>,
}

fn nonblocking(result: io::Result<usize>) -> io::Result<Option<usize>> {
    match result {
        Ok(count) => Ok(Some(count)),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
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

impl Session {
    pub fn new(stream: UnixStream) -> Self {
        Self {
            stream,
            phase: Phase::Read {
                bytes: vec![0; 4],
                used: 0,
                header: true,
                deadline: Instant::now() + ipc::FRAME_BUDGET,
            },
            subscription: None,
        }
    }

    pub fn unsubscribe(self, hub: &mut Hub) {
        if let Some((id, _)) = self.subscription {
            hub.unsubscribe(id);
        }
    }

    fn handle_request(
        &mut self,
        request: ipc::Request,
        deadline: Instant,
        hub: &mut Hub,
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

    pub fn poll(&mut self, hub: &mut Hub) -> io::Result<Progress> {
        // A subscription is receive-only after its one request. EOF (including
        // half-close), extra bytes and I/O failure terminate only this client.
        if self.subscription.is_some() {
            let mut extra = [0; 1];
            if nonblocking(self.stream.read(&mut extra))?.is_some() {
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
                    match nonblocking(self.stream.read(&mut bytes[*used..]))? {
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
                        self.handle_request(request, deadline, hub)?;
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
                    match nonblocking(self.stream.write(&bytes[*used..]))? {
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
                        After::Close => return Ok(Progress::Close),
                        After::Stop => return Ok(Progress::Stop),
                        After::Subscribe => self.phase = Phase::Subscribe,
                    }
                    return Ok(Progress::Pending);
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
