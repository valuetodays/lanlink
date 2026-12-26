//! Authenticated, dedicated event connection; no implicit start or replay.
use crate::{frame_error, native, protocol_error};
use lanlink_core::ipc::peer_events::{PeerEvent, decode_peer_event};
use lanlink_core::ipc::subscription::{self, FixtureEvent, SubscribeOutcome};
use lanlink_core::ipc::{self, ErrorCode, FRAME_BUDGET};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReceiveError {
    Protocol(ErrorCode),
    Disconnected,
    Cancelled,
}

impl From<ErrorCode> for ReceiveError {
    fn from(error: ErrorCode) -> Self {
        Self::Protocol(error)
    }
}

pub(crate) fn io_error(error: io::Error, stop: &AtomicBool) -> ReceiveError {
    if stop.load(Ordering::Relaxed) {
        return ReceiveError::Cancelled;
    }
    match error.kind() {
        io::ErrorKind::UnexpectedEof
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::BrokenPipe
        | io::ErrorKind::ConnectionAborted => ReceiveError::Disconnected,
        _ => frame_error(error).into(),
    }
}

/// A subscription can carry both the existing fixture and peer notifications.
#[derive(Debug, Eq, PartialEq)]
pub enum SubscriptionEvent {
    Fixture(FixtureEvent),
    Peer(PeerEvent),
}

fn decode(
    payload: &[u8],
    request_id: &str,
    subscription_id: &str,
) -> Result<SubscriptionEvent, ReceiveError> {
    let error = match subscription::decode_event(payload, subscription_id) {
        Ok(event) => return Ok(SubscriptionEvent::Fixture(event)),
        Err(error) => error,
    };
    if error == ipc::ProtocolError::InvalidFrame
        && let Ok(event) = decode_peer_event(payload, subscription_id)
    {
        return Ok(SubscriptionEvent::Peer(event));
    }
    match subscription::decode_ack(payload, request_id) {
        Ok(SubscribeOutcome::Failure(code)) => Err(code.into()),
        Err(ipc::ProtocolError::UnsupportedVersion) => Err(ErrorCode::UnsupportedVersion.into()),
        _ => Err(protocol_error(error).into()),
    }
}

pub struct Subscription {
    connection: native::Connection,
    request_id: String,
    subscription_id: String,
}

impl Subscription {
    pub fn connect(request_id: &str, stop: &AtomicBool) -> Result<Self, ReceiveError> {
        Self::connect_with(request_id, stop, native::subscription_connect)
    }

    pub(crate) fn connect_with(
        request_id: &str,
        stop: &AtomicBool,
        connect: impl FnOnce(Instant) -> Result<native::Connection, ErrorCode>,
    ) -> Result<Self, ReceiveError> {
        let payload = ipc::encode_request(request_id, "subscribe").map_err(protocol_error)?;
        let mut connection = connect(Instant::now() + ipc::CONNECT_BUDGET)?;
        let deadline = Instant::now() + FRAME_BUDGET;
        let mut transfer = |buffer: &mut [u8], write, deadline| {
            native::subscription_transfer(&mut connection, buffer, write, stop, Some(deadline))
        };
        ipc::write_frame(&mut transfer, &payload, deadline).map_err(|e| io_error(e, stop))?;
        let ack = ipc::read_frame(&mut transfer, deadline).map_err(|e| io_error(e, stop))?;
        match subscription::decode_ack(&ack, request_id).map_err(protocol_error)? {
            SubscribeOutcome::Accepted(subscription_id) => Ok(Self {
                connection,
                request_id: request_id.into(),
                subscription_id,
            }),
            SubscribeOutcome::Failure(code) => Err(code.into()),
        }
    }

    /// Consume exactly one new event. On error, drop the connection; a partial
    /// frame is never resumed or retried. The idle wait has no deadline for listen.
    pub fn receive_next(
        &mut self,
        deadline: Option<Instant>,
        stop: &AtomicBool,
    ) -> Result<SubscriptionEvent, ReceiveError> {
        let mut first = [0];
        let count =
            native::subscription_transfer(&mut self.connection, &mut first, false, stop, deadline)
                .map_err(|e| io_error(e, stop))?;
        if count != 1 {
            return Err(ReceiveError::Disconnected);
        }
        let frame_deadline = Instant::now() + FRAME_BUDGET;
        let frame_deadline = deadline.map_or(frame_deadline, |end| end.min(frame_deadline));
        let payload = ipc::read_frame_after_first_byte(
            &mut |buffer, write, deadline| {
                native::subscription_transfer(
                    &mut self.connection,
                    buffer,
                    write,
                    stop,
                    Some(deadline),
                )
            },
            first[0],
            frame_deadline,
        )
        .map_err(|e| io_error(e, stop))?;
        decode(&payload, &self.request_id, &self.subscription_id)
    }
}

// Dedicated CLI process handler: no daemon commands, allocation, logging or I/O
// in the callback. The CLI installs it once and exits after the command.
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "linux")]
unsafe extern "C" {
    fn signal(number: i32, handler: extern "C" fn(i32)) -> usize;
}

#[cfg(target_os = "linux")]
extern "C" fn interrupt(_: i32) {
    INTERRUPTED.store(true, Ordering::Relaxed);
}

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetConsoleCtrlHandler(handler: Option<extern "system" fn(u32) -> i32>, add: i32) -> i32;
}

#[cfg(target_os = "windows")]
extern "system" fn interrupt(event: u32) -> i32 {
    if event == 0 || event == 1 {
        INTERRUPTED.store(true, Ordering::Relaxed);
        return 1;
    }
    0
}

pub fn install_cli_interrupt_handler() -> io::Result<&'static AtomicBool> {
    // SAFETY: the static handler uses the native ABI and only stores an atomic.
    #[cfg(target_os = "linux")]
    if unsafe { signal(2, interrupt) } == usize::MAX {
        return Err(io::Error::last_os_error());
    }
    #[cfg(target_os = "windows")]
    {
        // SAFETY: the static handler remains valid throughout the CLI process.
        if unsafe { SetConsoleCtrlHandler(Some(interrupt), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // A parent can pass down the ignore-Ctrl+C attribute. Explicitly restore
        // normal delivery only in the receiving CLI, after registering its handler.
        // SAFETY: a null handler with FALSE clears the documented ignore attribute.
        if unsafe { SetConsoleCtrlHandler(None, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(&INTERRUPTED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_frames_are_correlated_and_never_second_ack() {
        let terminal = subscription::encode_ack(
            "r",
            SubscribeOutcome::Failure(ErrorCode::SubscriptionOverflow),
        )
        .unwrap();
        assert_eq!(
            decode(&terminal, "r", "s"),
            Err(ErrorCode::SubscriptionOverflow.into())
        );
        assert_eq!(
            decode(&terminal, "other", "s"),
            Err(ErrorCode::InvalidFrame.into())
        );
        let ack = subscription::encode_ack("r", SubscribeOutcome::Accepted("s".into())).unwrap();
        assert_eq!(decode(&ack, "r", "s"), Err(ErrorCode::InvalidFrame.into()));
        let event = subscription::encode_event("s", "e", "hello").unwrap();
        assert_eq!(
            decode(&event, "r", "s"),
            Ok(SubscriptionEvent::Fixture(FixtureEvent {
                subscription_id: "s".into(),
                event_id: "e".into(),
                text: "hello".into(),
            }))
        );
        assert_eq!(
            decode(&event, "r", "other"),
            Err(ErrorCode::InvalidFrame.into())
        );
    }

    #[test]
    fn typed_peer_events_and_malformed_frames() {
        use lanlink_core::ipc::peer_events::encode_peer_event;
        use lanlink_core::peer_table::{ChangeKind, PeerChange, PeerKey};

        for kind in [
            ChangeKind::Discovered,
            ChangeKind::Updated,
            ChangeKind::Stale,
            ChangeKind::Offline,
            ChangeKind::Reappeared,
            ChangeKind::Forgotten,
        ] {
            let change = PeerChange {
                kind,
                key: PeerKey {
                    interface_scope: 1,
                    endpoint: "192.0.2.1:2425".parse().unwrap(),
                    sender_name: vec![0xff; 255],
                    sender_host: vec![0xfe; 255],
                },
            };
            let payload = encode_peer_event("s", "e", &change).unwrap();
            assert_eq!(
                decode(&payload, "r", "other"),
                Err(ErrorCode::InvalidFrame.into())
            );
            assert_eq!(
                decode(&payload, "r", "s"),
                Ok(SubscriptionEvent::Peer(PeerEvent {
                    subscription_id: "s".into(),
                    event_id: "e".into(),
                    change,
                }))
            );
        }
        let payload = r#"{"v":1,"kind":"event","subscription_id":"s","event_id":"e","type":"peer.discovered","data":{"interface_scope":1,"ipv4":"192.0.2.1","port":2425,"name_hex":"61","host_hex":"62"}}"#;
        for (from, to) in [
            ("peer.discovered", "peer.unknown"),
            ("peer.discovered", "fixture.message"),
            ("\"port\":2425", "\"port\":2425,\"port\":2426"),
            ("\"name_hex\":\"61\"", "\"name_hex\":\"FF\""),
            ("\"name_hex\":\"61\"", "\"name_hex\":\"1b\""),
        ] {
            let invalid = payload.replace(from, to);
            assert_eq!(
                decode(invalid.as_bytes(), "r", "s"),
                Err(ErrorCode::InvalidFrame.into())
            );
        }
        let future = payload.replace("\"v\":1", "\"v\":2");
        assert_eq!(
            decode(future.as_bytes(), "r", "s"),
            Err(ErrorCode::UnsupportedVersion.into())
        );
        let terminal = subscription::encode_ack(
            "r",
            SubscribeOutcome::Failure(ErrorCode::SubscriptionOverflow),
        )
        .unwrap();
        assert_eq!(
            decode(&terminal, "r", "s"),
            Err(ErrorCode::SubscriptionOverflow.into())
        );
    }

    #[test]
    fn disconnect_and_cancellation_are_distinct() {
        let stop = AtomicBool::new(false);
        assert_eq!(
            io_error(io::ErrorKind::BrokenPipe.into(), &stop),
            ReceiveError::Disconnected
        );
        assert_eq!(
            io_error(io::ErrorKind::TimedOut.into(), &stop),
            ErrorCode::Timeout.into()
        );
        stop.store(true, Ordering::Relaxed);
        assert_eq!(
            io_error(io::ErrorKind::Interrupted.into(), &stop),
            ReceiveError::Cancelled
        );
    }
}
