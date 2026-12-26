//! Dedicated epoch-bound text event stream. No implicit enable, restart or replay.
use crate::subscription::{ReceiveError, io_error};
use crate::{native, protocol_error};
use lanlink_core::ipc::text::events::TextEvent;
use lanlink_core::ipc::text::subscription::{
    TextSubscription as AcceptedSubscription, decode_subscribe_response,
};
use lanlink_core::ipc::text::{TextCommand, TextOutcome, encode_text_request};
use lanlink_core::ipc::{self, ErrorCode};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// Dedicated current-user native connection. Errors are terminal, including
/// idle timeout and cancellation. A fresh subscription must be explicit.
pub struct TextSubscription {
    stream: Stream<native::Connection>,
}

impl TextSubscription {
    pub fn connect(
        request_id: &str,
        session: u64,
        stop: &AtomicBool,
    ) -> Result<Self, ReceiveError> {
        Self::connect_with(request_id, session, stop, native::subscription_connect)
    }

    pub(crate) fn connect_with(
        request_id: &str,
        session: u64,
        stop: &AtomicBool,
        connect: impl FnOnce(Instant) -> Result<native::Connection, ErrorCode>,
    ) -> Result<Self, ReceiveError> {
        Ok(Self {
            stream: Stream::connect(
                request_id,
                session,
                stop,
                connect,
                native::subscription_transfer,
            )?,
        })
    }

    pub fn subscription_id(&self) -> &str {
        self.stream.accepted.subscription_id()
    }

    pub fn session(&self) -> u64 {
        self.stream.accepted.session()
    }

    /// Wait for one event; None allows an unbounded idle wait, but the
    /// remainder of a started frame always has a bounded deadline.
    pub fn receive_next(
        &mut self,
        deadline: Option<Instant>,
        stop: &AtomicBool,
    ) -> Result<TextEvent, ReceiveError> {
        self.stream
            .receive_next(deadline, stop, native::subscription_transfer)
    }
}

fn check(deadline: Option<Instant>, stop: &AtomicBool) -> Result<(), ReceiveError> {
    if stop.load(Ordering::Relaxed) {
        return Err(ReceiveError::Cancelled);
    }
    if deadline.is_some_and(|end| Instant::now() >= end) {
        return Err(ErrorCode::Timeout.into());
    }
    Ok(())
}

fn sequence(event_id: &str) -> Result<u64, ReceiveError> {
    let value = event_id.strip_prefix("e-").ok_or(ErrorCode::InvalidFrame)?;
    let n: u64 = value.parse().map_err(|_| ErrorCode::InvalidFrame)?;
    if n == 0 || n.to_string() != value {
        return Err(ErrorCode::InvalidFrame.into());
    }
    Ok(n)
}

struct Stream<C> {
    connection: Option<C>,
    request_id: String,
    accepted: AcceptedSubscription,
    last_event: u64,
}

impl<C> Stream<C> {
    fn connect(
        request_id: &str,
        session: u64,
        stop: &AtomicBool,
        connect: impl FnOnce(Instant) -> Result<C, ErrorCode>,
        mut transfer: impl FnMut(
            &mut C,
            &mut [u8],
            bool,
            &AtomicBool,
            Option<Instant>,
        ) -> io::Result<usize>,
    ) -> Result<Self, ReceiveError> {
        let payload = encode_text_request(request_id, &TextCommand::Subscribe { session })
            .map_err(protocol_error)?;
        check(None, stop)?;
        let outer = Instant::now() + ipc::CONNECT_BUDGET + ipc::FRAME_BUDGET;
        let connect_deadline = outer - ipc::FRAME_BUDGET;
        let connected = connect(connect_deadline);
        check(Some(connect_deadline), stop)?;
        let mut connection = connected?;
        let deadline = (Instant::now() + ipc::FRAME_BUDGET).min(outer);
        let mut exchange = |buffer: &mut [u8], write, end| {
            transfer(&mut connection, buffer, write, stop, Some(end))
        };
        ipc::write_frame(&mut exchange, &payload, deadline).map_err(|e| io_error(e, stop))?;
        let ack = ipc::read_frame(&mut exchange, deadline).map_err(|e| io_error(e, stop))?;
        let outcome =
            decode_subscribe_response(&ack, request_id, session).map_err(protocol_error)?;
        check(Some(deadline), stop)?;
        let accepted = match outcome {
            TextOutcome::Success(accepted) => accepted,
            TextOutcome::Failure(code) => return Err(code.into()),
        };
        Ok(Self {
            connection: Some(connection),
            request_id: request_id.into(),
            accepted,
            last_event: 0,
        })
    }

    fn receive_next(
        &mut self,
        deadline: Option<Instant>,
        stop: &AtomicBool,
        mut transfer: impl FnMut(
            &mut C,
            &mut [u8],
            bool,
            &AtomicBool,
            Option<Instant>,
        ) -> io::Result<usize>,
    ) -> Result<TextEvent, ReceiveError> {
        // Restore the connection only after a fully validated new event.
        // All early returns close it, including partial-frame errors.
        let mut connection = self.connection.take().ok_or(ReceiveError::Disconnected)?;
        check(deadline, stop)?;
        let mut first = [0];
        let count = transfer(&mut connection, &mut first, false, stop, deadline)
            .map_err(|e| io_error(e, stop))?;
        check(deadline, stop)?;
        if count != 1 {
            return Err(ReceiveError::Disconnected);
        }
        let frame_deadline = Instant::now() + ipc::FRAME_BUDGET;
        let frame_deadline = deadline.map_or(frame_deadline, |end| end.min(frame_deadline));
        let payload = ipc::read_frame_after_first_byte(
            &mut |buffer, write, end| transfer(&mut connection, buffer, write, stop, Some(end)),
            first[0],
            frame_deadline,
        )
        .map_err(|e| io_error(e, stop))?;
        check(Some(frame_deadline), stop)?;
        let event = match self.accepted.decode_event(&payload) {
            Ok(event) => event,
            Err(error) => {
                if let Ok(TextOutcome::Failure(code)) =
                    decode_subscribe_response(&payload, &self.request_id, self.accepted.session())
                {
                    return Err(code.into());
                }
                return Err(protocol_error(error).into());
            }
        };
        let next = sequence(&event.event_id)?;
        if next <= self.last_event {
            return Err(ErrorCode::InvalidFrame.into());
        }
        check(Some(frame_deadline), stop)?;
        self.last_event = next;
        self.connection = Some(connection);
        Ok(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lanlink_core::ipc::subscription::{SubscribeOutcome, encode_ack, encode_event};
    use lanlink_core::ipc::text::events::{
        TextEventData, TextReceivedEvent, TextSendStatusEvent, encode_text_event,
    };
    use lanlink_core::ipc::text::subscription::encode_subscribe_response;
    use lanlink_core::ipmsg_text::TextEncoding;
    use lanlink_core::peer_table::PeerKey;
    use lanlink_core::text_send::{MessageId, SendStatus};
    use std::cell::Cell;
    use std::net::{Ipv4Addr, SocketAddrV4};
    use std::rc::Rc;

    struct Fake {
        wire: Vec<u8>,
        sent: Vec<u8>,
        offset: usize,
        drops: Rc<Cell<usize>>,
        tail_error: Option<io::ErrorKind>,
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
        }
    }

    impl Fake {
        fn transfer(
            &mut self,
            buffer: &mut [u8],
            write: bool,
            _stop: &AtomicBool,
            _deadline: Option<Instant>,
        ) -> io::Result<usize> {
            if write {
                self.sent.push(buffer[0]);
                return Ok(1);
            }
            if self.offset == self.wire.len() {
                return match self.tail_error {
                    Some(kind) => Err(kind.into()),
                    None => Ok(0),
                };
            }
            buffer[0] = self.wire[self.offset];
            self.offset += 1;
            Ok(1)
        }
    }

    fn append(wire: &mut Vec<u8>, payload: &[u8]) {
        wire.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        wire.extend_from_slice(payload);
    }

    fn ack(request: &str, session: u64) -> Vec<u8> {
        encode_subscribe_response(
            request,
            TextOutcome::Success(AcceptedSubscription::new("s-1".into(), session).unwrap()),
        )
        .unwrap()
    }

    fn status(id: &str, subscription: &str, session: u64) -> Vec<u8> {
        encode_text_event(
            subscription,
            id,
            &TextEventData::SendStatus(TextSendStatusEvent {
                id: MessageId {
                    session,
                    sequence: 1,
                },
                status: SendStatus::AckMatched,
            }),
        )
        .unwrap()
    }

    fn connect_fake(
        wire: Vec<u8>,
        stop: &AtomicBool,
    ) -> (Result<Stream<Fake>, ReceiveError>, Rc<Cell<usize>>) {
        let drops = Rc::new(Cell::new(0));
        let result = Stream::connect(
            "r",
            7,
            stop,
            |_| {
                Ok(Fake {
                    wire,
                    sent: Vec::new(),
                    offset: 0,
                    drops: drops.clone(),
                    tail_error: None,
                })
            },
            Fake::transfer,
        );
        (result, drops)
    }

    fn receive(stream: &mut Stream<Fake>) -> Result<TextEvent, ReceiveError> {
        stream.receive_next(None, &AtomicBool::new(false), Fake::transfer)
    }

    fn assert_terminal(stream: &mut Stream<Fake>, drops: &Cell<usize>, expected: ReceiveError) {
        assert!(matches!(receive(stream), Err(error) if error == expected));
        assert_eq!(drops.get(), 1);
        assert!(stream.connection.is_none());
        assert!(matches!(
            stream.receive_next(None, &AtomicBool::new(false), |_, _, _, _, _| {
                panic!("closed stream cannot transfer")
            }),
            Err(ReceiveError::Disconnected)
        ));
    }

    #[test]
    fn explicit_fragmented_ack_and_both_event_types_with_gaps() {
        let mut wire = Vec::new();
        append(&mut wire, &ack("r", 7));
        let received = TextEventData::Received(TextReceivedEvent {
            session: 7,
            peer: PeerKey {
                interface_scope: 1,
                endpoint: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 2425),
                sender_name: b"peer".to_vec(),
                sender_host: b"host".to_vec(),
            },
            packet_number: 42,
            encoding: TextEncoding::Utf8,
            body: "hello".into(),
            request_ack: true,
        });
        append(
            &mut wire,
            &encode_text_event("s-1", "e-3", &received).unwrap(),
        );
        append(&mut wire, &status("e-9", "s-1", 7));
        append(&mut wire, &status("e-18446744073709551615", "s-1", 7));
        let (stream, drops) = connect_fake(wire, &AtomicBool::new(false));
        let mut stream = stream.unwrap();
        let mut request = Vec::new();
        append(
            &mut request,
            &encode_text_request("r", &TextCommand::Subscribe { session: 7 }).unwrap(),
        );
        assert_eq!(stream.connection.as_ref().unwrap().sent, request);
        assert_eq!(stream.accepted.session(), 7);
        assert_eq!(stream.accepted.subscription_id(), "s-1");
        assert!(receive(&mut stream).unwrap().data == received);
        assert!(matches!(
            receive(&mut stream).unwrap().data,
            TextEventData::SendStatus(_)
        ));
        assert_eq!(
            receive(&mut stream).unwrap().event_id,
            "e-18446744073709551615"
        );
        assert_terminal(&mut stream, &drops, ReceiveError::Disconnected);
    }

    #[test]
    fn invalid_or_cancelled_request_never_connects() {
        for (request, session, stop, expected) in [
            ("", 7, false, ErrorCode::InvalidFrame.into()),
            ("r", 0, false, ErrorCode::InvalidFrame.into()),
            ("r", 7, true, ReceiveError::Cancelled),
        ] {
            let result = Stream::<Fake>::connect(
                request,
                session,
                &AtomicBool::new(stop),
                |_| panic!("invalid or cancelled request cannot connect"),
                Fake::transfer,
            );
            assert!(matches!(result, Err(error) if error == expected));
        }
    }

    #[test]
    fn wrong_ack_epoch_request_ordinary_and_denial_close_connection() {
        let denied =
            encode_subscribe_response("r", TextOutcome::Failure(ErrorCode::AccessDenied)).unwrap();
        for (payload, expected) in [
            (ack("other", 7), ErrorCode::InvalidFrame),
            (ack("r", 8), ErrorCode::InvalidFrame),
            (
                encode_ack("r", SubscribeOutcome::Accepted("s-1".into())).unwrap(),
                ErrorCode::InvalidFrame,
            ),
            (denied, ErrorCode::AccessDenied),
        ] {
            let mut wire = Vec::new();
            append(&mut wire, &payload);
            let (result, drops) = connect_fake(wire, &AtomicBool::new(false));
            assert!(matches!(result, Err(error) if error == expected.into()));
            assert_eq!(drops.get(), 1);
        }
    }

    #[test]
    fn duplicate_backward_and_noncanonical_event_ids_are_terminal() {
        for id in [
            "e-5",
            "e-4",
            "e-0",
            "e-06",
            "e-6x",
            "e-18446744073709551616",
            "x-6",
        ] {
            let mut wire = Vec::new();
            append(&mut wire, &ack("r", 7));
            append(&mut wire, &status("e-5", "s-1", 7));
            append(&mut wire, &status(id, "s-1", 7));
            append(&mut wire, &status("e-8", "s-1", 7));
            let (stream, drops) = connect_fake(wire, &AtomicBool::new(false));
            let mut stream = stream.unwrap();
            assert!(receive(&mut stream).is_ok());
            assert_terminal(&mut stream, &drops, ErrorCode::InvalidFrame.into());
        }
    }

    #[test]
    fn wrong_epoch_subscription_and_ordinary_event_are_terminal() {
        for payload in [
            status("e-1", "s-2", 7),
            status("e-1", "s-1", 8),
            encode_event("s-1", "e-1", "ordinary").unwrap(),
            ack("r", 7),
        ] {
            let mut wire = Vec::new();
            append(&mut wire, &ack("r", 7));
            append(&mut wire, &payload);
            let (stream, drops) = connect_fake(wire, &AtomicBool::new(false));
            assert_terminal(&mut stream.unwrap(), &drops, ErrorCode::InvalidFrame.into());
        }
    }

    #[test]
    fn correlated_overflow_and_revocation_terminate_without_replay() {
        for code in [ErrorCode::SubscriptionOverflow, ErrorCode::AccessDenied] {
            let mut wire = Vec::new();
            append(&mut wire, &ack("r", 7));
            append(
                &mut wire,
                &encode_subscribe_response("r", TextOutcome::Failure(code)).unwrap(),
            );
            append(&mut wire, &status("e-1", "s-1", 7));
            let (stream, drops) = connect_fake(wire, &AtomicBool::new(false));
            assert_terminal(&mut stream.unwrap(), &drops, code.into());
        }
    }

    #[test]
    fn partial_frame_eof_timeout_and_invalid_length_are_terminal() {
        for (tail, error, expected) in [
            (vec![0, 0], None, ReceiveError::Disconnected),
            (
                vec![0, 0],
                Some(io::ErrorKind::TimedOut),
                ErrorCode::Timeout.into(),
            ),
            (vec![0; 4], None, ErrorCode::InvalidFrame.into()),
            (vec![0, 0, 0, 5, b'{'], None, ReceiveError::Disconnected),
        ] {
            let mut wire = Vec::new();
            append(&mut wire, &ack("r", 7));
            wire.extend(tail);
            let (stream, drops) = connect_fake(wire, &AtomicBool::new(false));
            let mut stream = stream.unwrap();
            stream.connection.as_mut().unwrap().tail_error = error;
            assert_terminal(&mut stream, &drops, expected);
        }
    }

    #[test]
    fn frame_deadline_is_capped_and_cancellation_midframe_is_terminal() {
        let mut wire = Vec::new();
        append(&mut wire, &ack("r", 7));
        append(&mut wire, &status("e-1", "s-1", 7));
        let stop = AtomicBool::new(false);
        let (stream, drops) = connect_fake(wire, &stop);
        let mut stream = stream.unwrap();
        let end = Instant::now() + ipc::FRAME_BUDGET;
        let mut calls = 0;
        let result = stream.receive_next(Some(end), &stop, |conn, buffer, write, stop, limit| {
            assert!(!write);
            assert!(limit.unwrap() <= end);
            calls += 1;
            if calls == 2 {
                stop.store(true, Ordering::Relaxed);
                return Err(io::ErrorKind::Interrupted.into());
            }
            Fake::transfer(conn, buffer, write, stop, limit)
        });
        assert!(matches!(result, Err(ReceiveError::Cancelled)));
        assert_eq!(calls, 2);
        assert_eq!(drops.get(), 1);
        assert!(stream.connection.is_none());
    }

    #[test]
    fn caller_deadline_and_cancellation_close_without_reading() {
        for (deadline, cancelled, expected) in [
            (Some(Instant::now()), false, ErrorCode::Timeout.into()),
            (None, true, ReceiveError::Cancelled),
        ] {
            let mut wire = Vec::new();
            append(&mut wire, &ack("r", 7));
            append(&mut wire, &status("e-1", "s-1", 7));
            let (stream, drops) = connect_fake(wire, &AtomicBool::new(false));
            let mut stream = stream.unwrap();
            let result =
                stream.receive_next(deadline, &AtomicBool::new(cancelled), |_, _, _, _, _| {
                    panic!("expired or cancelled reader cannot transfer")
                });
            assert!(matches!(result, Err(error) if error == expected));
            assert_eq!(drops.get(), 1);
            assert!(stream.connection.is_none());
        }
    }
}
