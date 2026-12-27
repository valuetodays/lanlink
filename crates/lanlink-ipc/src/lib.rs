//! Native local IPC client, independent of CLI and daemon process management.
use lanlink_core::ipc::State;
#[cfg(any(target_os = "linux", target_os = "windows"))]
use lanlink_core::ipc::{self, ErrorCode, Outcome, ProtocolError};
#[cfg(any(target_os = "linux", target_os = "windows"))]
use std::{io, time::Instant};

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub mod private_fs;
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub mod subscription;
#[cfg(all(
    feature = "native-test-fixture",
    any(target_os = "linux", target_os = "windows")
))]
pub mod test_fixture;
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub mod text;
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub mod text_subscription;
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub mod users;
#[cfg(target_os = "windows")]
pub mod windows;
#[cfg(target_os = "linux")]
use linux as native;
#[cfg(target_os = "windows")]
use windows as native;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Method {
    Status,
    Stop,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::Stop => "stop",
        }
    }

    pub fn expected_state(self) -> State {
        match self {
            Self::Status => State::Running,
            Self::Stop => State::Stopping,
        }
    }
}

/// Contact the canonical endpoint for the current OS user; no implicit start,
/// fallback, retries after sending, or process termination.
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub fn request(method: Method, request_id: &str) -> Result<State, ErrorCode> {
    request_until(
        method,
        request_id,
        Instant::now() + ipc::CONNECT_BUDGET + ipc::FRAME_BUDGET,
    )
}

/// Cap both connection and exchange budgets by an absolute caller deadline.
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub fn request_until(
    method: Method,
    request_id: &str,
    deadline: Instant,
) -> Result<State, ErrorCode> {
    let result = native::request(method, request_id, deadline);
    if Instant::now() >= deadline {
        return Err(ErrorCode::Timeout);
    }
    result
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn frame_error(error: io::Error) -> ErrorCode {
    match error.kind() {
        io::ErrorKind::TimedOut => ErrorCode::Timeout,
        io::ErrorKind::PermissionDenied => ErrorCode::AccessDenied,
        io::ErrorKind::InvalidData
        | io::ErrorKind::UnexpectedEof
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::BrokenPipe => ErrorCode::InvalidFrame,
        _ => ErrorCode::Internal,
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn protocol_error(error: ProtocolError) -> ErrorCode {
    match error {
        ProtocolError::InvalidFrame => ErrorCode::InvalidFrame,
        ProtocolError::UnsupportedVersion => ErrorCode::UnsupportedVersion,
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn exchange(
    method: Method,
    request_id: &str,
    payload: &[u8],
    deadline: Instant,
    mut transfer: impl FnMut(&mut [u8], bool, Instant) -> io::Result<usize>,
) -> Result<State, ErrorCode> {
    ipc::write_frame(&mut transfer, payload, deadline).map_err(frame_error)?;
    let response = ipc::read_frame(&mut transfer, deadline).map_err(frame_error)?;
    match ipc::decode_response(&response, request_id).map_err(protocol_error)? {
        Outcome::Success(state) if state == method.expected_state() => Ok(state),
        Outcome::Success(_) => Err(ErrorCode::InvalidFrame),
        Outcome::Failure(code) => Err(code),
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "windows")))]
mod tests {
    use super::*;

    #[test]
    fn expired_caller_deadline_never_contacts_endpoint() {
        assert_eq!(
            request_until(Method::Stop, "expired", Instant::now()),
            Err(ErrorCode::Timeout)
        );
    }
}
