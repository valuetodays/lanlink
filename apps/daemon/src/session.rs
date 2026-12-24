//! Shared nonblocking connection state; at most one incomplete frame per direction.
use crate::control;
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
            // Discovery is not enabled yet. This path creates no network socket.
            let payload = ipc::users::encode_response(
                &request.request_id,
                ipc::users::UsersOutcome::Disabled,
            )?;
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

    pub fn poll(&mut self, hub: &mut Hub) -> io::Result<Progress> {
        // A subscription is receive-only after its one request. EOF (including
        // half-close), extra bytes and I/O failure terminate only this client.
        if self.subscription.is_some() && !matches!(self.phase, Phase::Drain { .. }) {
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
