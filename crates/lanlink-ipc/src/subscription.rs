//! Authenticated, dedicated event connection; no implicit start or replay.
use crate::{frame_error, native, protocol_error};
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

fn io_error(error: io::Error, stop: &AtomicBool) -> ReceiveError {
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

fn decode(
    payload: &[u8],
    request_id: &str,
    subscription_id: &str,
) -> Result<FixtureEvent, ReceiveError> {
    match subscription::decode_event(payload, subscription_id) {
        Ok(event) => Ok(event),
        Err(error) => match subscription::decode_ack(payload, request_id) {
            Ok(SubscribeOutcome::Failure(code)) => Err(code.into()),
            Err(lanlink_core::ipc::ProtocolError::UnsupportedVersion) => {
                Err(ErrorCode::UnsupportedVersion.into())
            }
            _ => Err(protocol_error(error).into()),
        },
    }
}

pub struct Subscription {
    connection: native::Connection,
    request_id: String,
    subscription_id: String,
}

impl Subscription {
    pub fn connect(request_id: &str, stop: &AtomicBool) -> Result<Self, ReceiveError> {
        let payload = ipc::encode_request(request_id, "subscribe").map_err(protocol_error)?;
        let mut connection = native::subscription_connect(Instant::now() + ipc::CONNECT_BUDGET)?;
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
    ) -> Result<FixtureEvent, ReceiveError> {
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
        assert_eq!(decode(&event, "r", "s").unwrap().text, "hello");
        assert_eq!(
            decode(&event, "r", "other"),
            Err(ErrorCode::InvalidFrame.into())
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
