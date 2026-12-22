//! Native local IPC client, independent of CLI and daemon process management.
#[cfg(target_os = "linux")]
use lanlink_core::ipc::ErrorCode;
use lanlink_core::ipc::State;

#[cfg(target_os = "linux")]
pub mod linux;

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
#[cfg(target_os = "linux")]
pub fn request(method: Method, request_id: &str) -> Result<State, ErrorCode> {
    linux::request(method, request_id)
}
