//! Shared v1 lifecycle JSON and bounded byte-stream framing.
//! Neither application owns a separate interpretation of the wire format.
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::value::RawValue;
use std::fmt;
use std::io;
use std::time::{Duration, Instant};

pub const MAX_FRAME: usize = 65_536;
pub const FRAME_BUDGET: Duration = Duration::from_secs(5);
pub const CONNECT_BUDGET: Duration = Duration::from_secs(3);
const VERSION: u64 = 1;

pub mod peer_events;
pub mod subscription;
pub mod text;
pub mod users;
pub mod users_snapshot;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProtocolError {
    InvalidFrame,
    UnsupportedVersion,
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidFrame => "INVALID_FRAME",
            Self::UnsupportedVersion => "UNSUPPORTED_VERSION",
        })
    }
}

impl std::error::Error for ProtocolError {}

impl From<ProtocolError> for io::Error {
    fn from(error: ProtocolError) -> Self {
        Self::new(io::ErrorKind::InvalidData, error)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    NotRunning,
    AccessDenied,
    AddressInUse,
    Timeout,
    InvalidFrame,
    UnsupportedVersion,
    UnknownMethod,
    ResourceLimit,
    SubscriptionOverflow,
    Internal,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Running,
    Stopping,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    Success(State),
    Failure(ErrorCode),
}

#[derive(Debug, Eq, PartialEq)]
pub struct Request {
    pub request_id: String,
    pub method: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct EmptyParams {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RequestIn {
    v: u64,
    kind: String,
    request_id: String,
    method: String,
    params: Box<RawValue>,
}

#[derive(Serialize)]
struct RequestOut<'a> {
    v: u64,
    kind: &'static str,
    request_id: &'a str,
    method: &'a str,
    params: EmptyParams,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ResultBody {
    state: State,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ErrorBody {
    code: ErrorCode,
}

// Missing and explicit null must not be conflated; an explicit null is
// retained as a RawValue and rejected by the required object check.
fn present<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Box<RawValue>>, D::Error> {
    Box::<RawValue>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResponseIn {
    v: u64,
    kind: String,
    request_id: String,
    ok: bool,
    #[serde(default, deserialize_with = "present")]
    result: Option<Box<RawValue>>,
    #[serde(default, deserialize_with = "present")]
    error: Option<Box<RawValue>>,
}

#[derive(Serialize)]
struct ResponseOut<'a> {
    v: u64,
    kind: &'static str,
    request_id: &'a str,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<ResultBody>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<ErrorBody>,
}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn object<T: DeserializeOwned>(payload: &[u8]) -> Result<T, ProtocolError> {
    if payload.is_empty() || payload.len() > MAX_FRAME {
        return Err(ProtocolError::InvalidFrame);
    }
    let value = std::str::from_utf8(payload).map_err(|_| ProtocolError::InvalidFrame)?;
    // Serde also supports positional struct sequences; our wire requires objects.
    if !value
        .trim_start_matches([' ', '\t', '\r', '\n'])
        .starts_with('{')
    {
        return Err(ProtocolError::InvalidFrame);
    }
    // Typed fields reject duplicates (including escaped key aliases) and unknowns.
    // Never propagate parser text containing untrusted request data into logs.
    serde_json::from_str(value).map_err(|_| ProtocolError::InvalidFrame)
}

fn version(v: u64) -> Result<(), ProtocolError> {
    if v != VERSION {
        return Err(ProtocolError::UnsupportedVersion);
    }
    Ok(())
}

fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, ProtocolError> {
    let payload = serde_json::to_vec(value).map_err(|_| ProtocolError::InvalidFrame)?;
    if payload.is_empty() || payload.len() > MAX_FRAME {
        return Err(ProtocolError::InvalidFrame);
    }
    Ok(payload)
}

pub fn encode_request(request_id: &str, method: &str) -> Result<Vec<u8>, ProtocolError> {
    if !identifier(request_id) || !identifier(method) {
        return Err(ProtocolError::InvalidFrame);
    }
    encode(&RequestOut {
        v: VERSION,
        kind: "request",
        request_id,
        method,
        params: EmptyParams {},
    })
}

fn request_envelope(payload: &[u8]) -> Result<RequestIn, ProtocolError> {
    let request: RequestIn = object(payload)?;
    version(request.v)?;
    if request.kind != "request" || !identifier(&request.request_id) || !identifier(&request.method)
    {
        return Err(ProtocolError::InvalidFrame);
    }
    Ok(request)
}

fn empty_request(request: RequestIn) -> Result<Request, ProtocolError> {
    let _: EmptyParams = object(request.params.get().as_bytes())?;
    Ok(Request {
        request_id: request.request_id,
        method: request.method,
    })
}

pub fn decode_request(payload: &[u8]) -> Result<Request, ProtocolError> {
    empty_request(request_envelope(payload)?)
}

/// One strictly decoded request. No Debug because text may contain private data.
pub enum DaemonRequest {
    Control(Request),
    Text(text::TextRequest),
}

/// Select by validated method, never by trying a different schema on failure.
pub fn decode_daemon_request(payload: &[u8]) -> Result<DaemonRequest, ProtocolError> {
    let request = request_envelope(payload)?;
    match request.method.as_str() {
        "text_status" | "text_candidate" | "text_send" | "text_subscribe" => {
            text::decode_envelope(request).map(DaemonRequest::Text)
        }
        _ => empty_request(request).map(DaemonRequest::Control),
    }
}

pub fn encode_response(request_id: &str, outcome: Outcome) -> Result<Vec<u8>, ProtocolError> {
    if !identifier(request_id) {
        return Err(ProtocolError::InvalidFrame);
    }
    let (result, error) = match outcome {
        Outcome::Success(state) => (Some(ResultBody { state }), None),
        Outcome::Failure(code) => (None, Some(ErrorBody { code })),
    };
    encode(&ResponseOut {
        v: VERSION,
        kind: "response",
        request_id,
        ok: result.is_some(),
        result,
        error,
    })
}

pub fn decode_response(
    payload: &[u8],
    expected_request_id: &str,
) -> Result<Outcome, ProtocolError> {
    let response: ResponseIn = object(payload)?;
    version(response.v)?;
    if response.kind != "response"
        || !identifier(&response.request_id)
        || response.request_id != expected_request_id
    {
        return Err(ProtocolError::InvalidFrame);
    }
    match (response.ok, response.result, response.error) {
        (true, Some(result), None) => {
            let body: ResultBody = object(result.get().as_bytes())?;
            Ok(Outcome::Success(body.state))
        }
        (false, None, Some(error)) => {
            let body: ErrorBody = object(error.get().as_bytes())?;
            Ok(Outcome::Failure(body.code))
        }
        _ => Err(ProtocolError::InvalidFrame),
    }
}

fn exact(
    transfer: &mut impl FnMut(&mut [u8], bool, Instant) -> io::Result<usize>,
    mut buffer: &mut [u8],
    write: bool,
    deadline: Instant,
) -> io::Result<()> {
    while !buffer.is_empty() {
        if Instant::now() >= deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let count = transfer(buffer, write, deadline)?;
        if Instant::now() >= deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        if count == 0 || count > buffer.len() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        buffer = &mut buffer[count..];
    }
    Ok(())
}

/// Read exactly one payload, checking the bound before allocating.
/// The caller supplies one absolute deadline for the entire exchange.
pub fn read_frame(
    transfer: &mut impl FnMut(&mut [u8], bool, Instant) -> io::Result<usize>,
    deadline: Instant,
) -> io::Result<Vec<u8>> {
    let mut head = [0; 4];
    exact(transfer, &mut head, false, deadline)?;
    read_payload(transfer, head, deadline)
}

/// Read the remainder of an event frame after waiting for its first byte.
pub fn read_frame_after_first_byte(
    transfer: &mut impl FnMut(&mut [u8], bool, Instant) -> io::Result<usize>,
    first: u8,
    deadline: Instant,
) -> io::Result<Vec<u8>> {
    let mut head = [first, 0, 0, 0];
    exact(transfer, &mut head[1..], false, deadline)?;
    read_payload(transfer, head, deadline)
}

fn read_payload(
    transfer: &mut impl FnMut(&mut [u8], bool, Instant) -> io::Result<usize>,
    head: [u8; 4],
    deadline: Instant,
) -> io::Result<Vec<u8>> {
    let len = u32::from_be_bytes(head) as usize;
    if len == 0 || len > MAX_FRAME {
        return Err(ProtocolError::InvalidFrame.into());
    }
    let mut payload = vec![0; len];
    exact(transfer, &mut payload, false, deadline)?;
    Ok(payload)
}

/// Write exactly one bounded frame without extending the deadline on progress.
pub fn write_frame(
    transfer: &mut impl FnMut(&mut [u8], bool, Instant) -> io::Result<usize>,
    payload: &[u8],
    deadline: Instant,
) -> io::Result<()> {
    if payload.is_empty() || payload.len() > MAX_FRAME {
        return Err(ProtocolError::InvalidFrame.into());
    }
    let mut frame = (payload.len() as u32).to_be_bytes().to_vec();
    frame.extend_from_slice(payload);
    exact(transfer, &mut frame, true, deadline)
}

#[cfg(test)]
mod tests;
