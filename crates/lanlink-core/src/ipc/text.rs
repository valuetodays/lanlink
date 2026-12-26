//! Typed text IPC requests and responses. No dispatch or authorization.
use super::peer_events::KeyWire;
use super::{
    EmptyParams, ErrorBody, ErrorCode, ProtocolError, RequestIn, ResponseIn, VERSION, encode,
    identifier, object, version,
};
use crate::ipmsg_text::{TextEncoding, message};
use crate::peer_snapshot::valid_key;
use crate::peer_table::PeerKey;
use crate::text_send::MessageId;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

pub mod events;
pub mod subscription;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextAvailability {
    Disabled,
    Pending,
    Active(u64),
    Closed,
}

/// Untrusted input. Shape validation does not grant permission.
/// Deliberately no Debug implementation: contains private text.
#[derive(Eq, PartialEq)]
pub struct TextSendRequest {
    pub session: u64,
    pub peer: PeerKey,
    pub encoding: TextEncoding,
    pub body: String,
    pub request_ack: bool,
}

#[derive(Eq, PartialEq)]
pub enum TextCommand {
    Status,
    Candidate,
    Send(TextSendRequest),
    Subscribe { session: u64 },
}

#[derive(Eq, PartialEq)]
pub struct TextRequest {
    pub request_id: String,
    pub command: TextCommand,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextOutcome<T> {
    Success(T),
    Failure(ErrorCode),
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum WireEncoding {
    Ascii,
    Utf8,
}

impl From<TextEncoding> for WireEncoding {
    fn from(value: TextEncoding) -> Self {
        match value {
            TextEncoding::Ascii => Self::Ascii,
            TextEncoding::Utf8 => Self::Utf8,
        }
    }
}

impl From<WireEncoding> for TextEncoding {
    fn from(value: WireEncoding) -> Self {
        match value {
            WireEncoding::Ascii => Self::Ascii,
            WireEncoding::Utf8 => Self::Utf8,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CandidateBody {
    candidate_session: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SubscribeParams {
    session: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SendBody<P, B> {
    session: String,
    peer: P,
    encoding: WireEncoding,
    body: B,
    request_ack: bool,
}

#[derive(Serialize)]
struct RequestOut<'a, T> {
    v: u64,
    kind: &'static str,
    request_id: &'a str,
    method: &'static str,
    params: T,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum WireState {
    Disabled,
    Pending,
    Active,
    Closed,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct StatusBody<T> {
    state: WireState,
    session: T,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct IdBody {
    session: String,
    sequence: String,
}

#[derive(Serialize)]
struct ResponseOut<'a, T> {
    v: u64,
    kind: &'static str,
    request_id: &'a str,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<ErrorBody>,
}

fn counter(value: &str) -> Result<u64, ProtocolError> {
    let n: u64 = value.parse().map_err(|_| ProtocolError::InvalidFrame)?;
    if n == 0 || n.to_string() != value {
        return Err(ProtocolError::InvalidFrame);
    }
    Ok(n)
}

fn counter_string(value: u64) -> Result<String, ProtocolError> {
    if value == 0 {
        return Err(ProtocolError::InvalidFrame);
    }
    Ok(value.to_string())
}

fn valid_text_peer(peer: &PeerKey) -> bool {
    let identity = |bytes: &[u8]| {
        std::str::from_utf8(bytes).is_ok_and(|name| !name.chars().any(char::is_control))
    };
    peer.interface_scope != 0
        && valid_key(peer)
        && identity(&peer.sender_name)
        && identity(&peer.sender_host)
}

fn validate_send(send: &TextSendRequest) -> Result<(), ProtocolError> {
    if send.session == 0 || !valid_text_peer(&send.peer) {
        return Err(ProtocolError::InvalidFrame);
    }
    // This bounds the body only; the complete outgoing UDP envelope must
    // independently fit the datagram limit using the actual local identity.
    message(send.encoding, send.body.as_bytes()).map_err(|_| ProtocolError::InvalidFrame)?;
    Ok(())
}

pub fn encode_text_request(
    request_id: &str,
    command: &TextCommand,
) -> Result<Vec<u8>, ProtocolError> {
    if !identifier(request_id) {
        return Err(ProtocolError::InvalidFrame);
    }
    match command {
        TextCommand::Status => encode(&RequestOut {
            v: VERSION,
            kind: "request",
            request_id,
            method: "text_status",
            params: EmptyParams {},
        }),
        TextCommand::Candidate => encode(&RequestOut {
            v: VERSION,
            kind: "request",
            request_id,
            method: "text_candidate",
            params: EmptyParams {},
        }),
        TextCommand::Subscribe { session } => encode(&RequestOut {
            v: VERSION,
            kind: "request",
            request_id,
            method: "text_subscribe",
            params: SubscribeParams {
                session: counter_string(*session)?,
            },
        }),
        TextCommand::Send(send) => {
            validate_send(send)?;
            encode(&RequestOut {
                v: VERSION,
                kind: "request",
                request_id,
                method: "text_send",
                params: SendBody {
                    session: counter_string(send.session)?,
                    peer: KeyWire::from(&send.peer),
                    encoding: send.encoding.into(),
                    body: send.body.as_str(),
                    request_ack: send.request_ack,
                },
            })
        }
    }
}

pub fn decode_text_request(payload: &[u8]) -> Result<TextRequest, ProtocolError> {
    decode_envelope(super::request_envelope(payload)?)
}

pub(super) fn decode_envelope(request: RequestIn) -> Result<TextRequest, ProtocolError> {
    let command = match request.method.as_str() {
        "text_status" => {
            let _: EmptyParams = object(request.params.get().as_bytes())?;
            TextCommand::Status
        }
        "text_candidate" => {
            let _: EmptyParams = object(request.params.get().as_bytes())?;
            TextCommand::Candidate
        }
        "text_subscribe" => {
            let body: SubscribeParams = object(request.params.get().as_bytes())?;
            TextCommand::Subscribe {
                session: counter(&body.session)?,
            }
        }
        "text_send" => {
            let body: SendBody<Box<RawValue>, String> = object(request.params.get().as_bytes())?;
            let send = TextSendRequest {
                session: counter(&body.session)?,
                peer: object::<KeyWire>(body.peer.get().as_bytes())?.into_key()?,
                encoding: body.encoding.into(),
                body: body.body,
                request_ack: body.request_ack,
            };
            validate_send(&send)?;
            TextCommand::Send(send)
        }
        _ => return Err(ProtocolError::InvalidFrame),
    };
    Ok(TextRequest {
        request_id: request.request_id,
        command,
    })
}

fn encode_result<T: Serialize>(
    request_id: &str,
    outcome: TextOutcome<T>,
) -> Result<Vec<u8>, ProtocolError> {
    if !identifier(request_id) {
        return Err(ProtocolError::InvalidFrame);
    }
    let (result, error) = match outcome {
        TextOutcome::Success(body) => (Some(body), None),
        TextOutcome::Failure(code) => (None, Some(ErrorBody { code })),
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

fn decode_result(
    payload: &[u8],
    expected_request_id: &str,
) -> Result<TextOutcome<Box<RawValue>>, ProtocolError> {
    let response: ResponseIn = object(payload)?;
    version(response.v)?;
    if response.kind != "response"
        || !identifier(&response.request_id)
        || response.request_id != expected_request_id
    {
        return Err(ProtocolError::InvalidFrame);
    }
    match (response.ok, response.result, response.error) {
        (true, Some(body), None) => Ok(TextOutcome::Success(body)),
        (false, None, Some(error)) => {
            let body: ErrorBody = object(error.get().as_bytes())?;
            Ok(TextOutcome::Failure(body.code))
        }
        _ => Err(ProtocolError::InvalidFrame),
    }
}

/// Read-only first-subscription hint. A candidate is not an active grant.
pub fn encode_candidate_response(
    request_id: &str,
    outcome: TextOutcome<u64>,
) -> Result<Vec<u8>, ProtocolError> {
    let wire = match outcome {
        TextOutcome::Failure(code) => TextOutcome::Failure(code),
        TextOutcome::Success(epoch) => TextOutcome::Success(CandidateBody {
            candidate_session: counter_string(epoch)?,
        }),
    };
    encode_result(request_id, wire)
}

pub fn decode_candidate_response(
    payload: &[u8],
    expected_request_id: &str,
) -> Result<TextOutcome<u64>, ProtocolError> {
    match decode_result(payload, expected_request_id)? {
        TextOutcome::Failure(code) => Ok(TextOutcome::Failure(code)),
        TextOutcome::Success(raw) => {
            let body: CandidateBody = object(raw.get().as_bytes())?;
            Ok(TextOutcome::Success(counter(&body.candidate_session)?))
        }
    }
}

pub fn encode_status_response(
    request_id: &str,
    outcome: TextOutcome<TextAvailability>,
) -> Result<Vec<u8>, ProtocolError> {
    let wire = match outcome {
        TextOutcome::Failure(code) => TextOutcome::Failure(code),
        TextOutcome::Success(value) => {
            let (state, session) = match value {
                TextAvailability::Disabled => (WireState::Disabled, None),
                TextAvailability::Pending => (WireState::Pending, None),
                TextAvailability::Active(epoch) => {
                    (WireState::Active, Some(counter_string(epoch)?))
                }
                TextAvailability::Closed => (WireState::Closed, None),
            };
            TextOutcome::Success(StatusBody { state, session })
        }
    };
    encode_result(request_id, wire)
}

pub fn decode_status_response(
    payload: &[u8],
    expected_request_id: &str,
) -> Result<TextOutcome<TextAvailability>, ProtocolError> {
    match decode_result(payload, expected_request_id)? {
        TextOutcome::Failure(code) => Ok(TextOutcome::Failure(code)),
        TextOutcome::Success(raw) => {
            let body: StatusBody<Box<RawValue>> = object(raw.get().as_bytes())?;
            let state = match body.state {
                WireState::Active => {
                    let epoch: String = serde_json::from_str(body.session.get())
                        .map_err(|_| ProtocolError::InvalidFrame)?;
                    TextAvailability::Active(counter(&epoch)?)
                }
                _ if body.session.get() != "null" => return Err(ProtocolError::InvalidFrame),
                WireState::Disabled => TextAvailability::Disabled,
                WireState::Pending => TextAvailability::Pending,
                WireState::Closed => TextAvailability::Closed,
            };
            Ok(TextOutcome::Success(state))
        }
    }
}

/// Success means locally accepted/enqueued, not UDP submission, ACK or delivery.
pub fn encode_send_response(
    request_id: &str,
    outcome: TextOutcome<MessageId>,
) -> Result<Vec<u8>, ProtocolError> {
    let wire = match outcome {
        TextOutcome::Failure(code) => TextOutcome::Failure(code),
        TextOutcome::Success(id) => TextOutcome::Success(IdBody {
            session: counter_string(id.session)?,
            sequence: counter_string(id.sequence)?,
        }),
    };
    encode_result(request_id, wire)
}

pub fn decode_send_response(
    payload: &[u8],
    expected_request_id: &str,
    expected_session: u64,
) -> Result<TextOutcome<MessageId>, ProtocolError> {
    if expected_session == 0 {
        return Err(ProtocolError::InvalidFrame);
    }
    match decode_result(payload, expected_request_id)? {
        TextOutcome::Failure(code) => Ok(TextOutcome::Failure(code)),
        TextOutcome::Success(raw) => {
            let body: IdBody = object(raw.get().as_bytes())?;
            let session = counter(&body.session)?;
            if session != expected_session {
                return Err(ProtocolError::InvalidFrame);
            }
            Ok(TextOutcome::Success(MessageId {
                session,
                sequence: counter(&body.sequence)?,
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipmsg_discovery::MAX_DATAGRAM_BYTES;
    use std::net::{Ipv4Addr, SocketAddrV4};

    fn send() -> TextSendRequest {
        TextSendRequest {
            session: u64::MAX,
            peer: PeerKey {
                interface_scope: 7,
                endpoint: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 2425),
                sender_name: b"peer".to_vec(),
                sender_host: b"host".to_vec(),
            },
            encoding: TextEncoding::Utf8,
            body: "hello:你好\nnext\tline".into(),
            request_ack: true,
        }
    }

    #[test]
    fn candidate_session_is_read_only_and_distinct_from_active_status() {
        let request = encode_text_request("r", &TextCommand::Candidate).unwrap();
        assert!(matches!(
            super::super::decode_daemon_request(&request).unwrap(),
            super::super::DaemonRequest::Text(TextRequest {
                command: TextCommand::Candidate,
                ..
            })
        ));
        let result = TextOutcome::Success(u64::MAX);
        let bytes = encode_candidate_response("r", result).unwrap();
        assert_eq!(decode_candidate_response(&bytes, "r"), Ok(result));
        assert!(decode_candidate_response(&bytes, "s").is_err());
        assert!(decode_status_response(&bytes, "r").is_err());
        let active = TextOutcome::Success(TextAvailability::Active(7));
        let bytes = encode_status_response("r", active).unwrap();
        assert!(decode_candidate_response(&bytes, "r").is_err());
        assert!(encode_candidate_response("r", TextOutcome::Success(0)).is_err());
    }

    #[test]
    fn candidate_rejects_client_epoch_and_noncanonical_responses() {
        let supplied = br#"{"v":1,"kind":"request","request_id":"r",
            "method":"text_candidate","params":{"session":"1"}}"#;
        assert!(super::super::decode_daemon_request(supplied).is_err());
        let valid = encode_candidate_response("r", TextOutcome::Success(7)).unwrap();
        let json = String::from_utf8(valid).unwrap();
        for bad in [
            "7",
            "null",
            r#""0""#,
            r#""07""#,
            r#""18446744073709551616""#,
        ] {
            let invalid = json.replace(r#""7""#, bad);
            assert!(decode_candidate_response(invalid.as_bytes(), "r").is_err());
        }
    }

    #[test]
    fn status_round_trip_all_states_and_failure() {
        let command = TextCommand::Status;
        let payload = encode_text_request("r-1", &command).unwrap();
        assert_eq!(
            payload,
            br#"{"v":1,"kind":"request","request_id":"r-1","method":"text_status","params":{}}"#
        );
        let decoded = decode_text_request(&payload).unwrap();
        assert!(decoded.command == command);
        assert_eq!(decoded.request_id, "r-1");
        for state in [
            TextAvailability::Disabled,
            TextAvailability::Pending,
            TextAvailability::Active(u64::MAX),
            TextAvailability::Closed,
        ] {
            let outcome = TextOutcome::Success(state);
            let payload = encode_status_response("r", outcome).unwrap();
            assert_eq!(decode_status_response(&payload, "r"), Ok(outcome));
            assert!(decode_status_response(&payload, "wrong").is_err());
            assert!(decode_send_response(&payload, "r", 1).is_err());
        }
        let failure = TextOutcome::Failure(ErrorCode::AccessDenied);
        let payload = encode_status_response("r", failure).unwrap();
        assert_eq!(decode_status_response(&payload, "r"), Ok(failure));
        assert!(
            encode_status_response("r", TextOutcome::Success(TextAvailability::Active(0))).is_err()
        );
    }

    #[test]
    fn status_schema_rejects_invalid_states_and_sessions() {
        let good = r#"{"v":1,"kind":"response","request_id":"r","ok":true,"result":{"state":"active","session":"1"}}"#;
        for (from, to) in [
            (r#""1""#, "null"),
            (r#""1""#, "1"),
            (r#""1""#, r#""01""#),
            (r#""1""#, r#""0""#),
            (r#""1""#, r#""18446744073709551616""#),
            (r#","session":"1""#, ""),
            (r#""active""#, r#""disabled""#),
            (r#""active""#, r#""other""#),
            (r#""session":"1""#, r#""session":"1","session":"2""#),
        ] {
            assert!(decode_status_response(good.replace(from, to).as_bytes(), "r").is_err());
        }
    }

    #[test]
    fn full_peer_and_text_round_trip() {
        for (encoding, body, ack) in [
            (TextEncoding::Utf8, "hello:你好\nnext\tline", true),
            (TextEncoding::Ascii, "hello:world\nnext\tline", false),
        ] {
            let mut value = send();
            value.encoding = encoding;
            value.body = body.into();
            value.request_ack = ack;
            let command = TextCommand::Send(value);
            let payload = encode_text_request("send-1", &command).unwrap();
            let decoded = decode_text_request(&payload).unwrap();
            assert_eq!(decoded.request_id, "send-1");
            assert!(decoded.command == command);
            assert!(
                String::from_utf8(payload)
                    .unwrap()
                    .contains(r#""session":"18446744073709551615""#)
            );
        }
    }

    #[test]
    fn invalid_peer_and_epoch_rejected_on_encode() {
        let mut value = send();
        value.session = 0;
        assert!(encode_text_request("r", &TextCommand::Send(value)).is_err());
        let mut value = send();
        value.peer.interface_scope = 0;
        assert!(encode_text_request("r", &TextCommand::Send(value)).is_err());
        let mut value = send();
        value.peer.endpoint.set_port(0);
        assert!(encode_text_request("r", &TextCommand::Send(value)).is_err());
        for name in [vec![0xff], vec![b'\n'], vec![]] {
            let mut value = send();
            value.peer.sender_name = name;
            assert!(encode_text_request("r", &TextCommand::Send(value)).is_err());
        }
    }

    #[test]
    fn body_limits_and_encoding_rejected_without_truncation() {
        for body in ["", "a\0b", "a\rb", "a\u{7f}b"] {
            let mut value = send();
            value.body = body.into();
            assert!(encode_text_request("r", &TextCommand::Send(value)).is_err());
        }
        let mut value = send();
        value.encoding = TextEncoding::Ascii;
        assert!(encode_text_request("r", &TextCommand::Send(value)).is_err());
        let mut value = send();
        value.body = "a".repeat(MAX_DATAGRAM_BYTES);
        let command = TextCommand::Send(value);
        let payload = encode_text_request("r", &command).unwrap();
        assert!(decode_text_request(&payload).unwrap().command == command);
        let mut value = send();
        value.body = "a".repeat(MAX_DATAGRAM_BYTES + 1);
        assert!(encode_text_request("r", &TextCommand::Send(value)).is_err());
    }

    #[test]
    fn strict_send_decoder_rejects_malformed_fields() {
        let good = r#"{"v":1,"kind":"request","request_id":"r","method":"text_send","params":{"session":"1","peer":{"interface_scope":7,"ipv4":"192.0.2.1","port":2425,"name_hex":"70656572","host_hex":"686f7374"},"encoding":"ascii","body":"hello","request_ack":true}}"#;
        assert!(decode_text_request(good.as_bytes()).is_ok());
        for (from, to) in [
            (r#""session":"1""#, r#""session":1"#),
            (r#""session":"1""#, r#""session":"0""#),
            (r#""interface_scope":7"#, r#""interface_scope":0"#),
            (r#""port":2425"#, r#""port":0"#),
            (r#""port":2425"#, r#""port":2425,"port":2426"#),
            (r#""port":2425"#, r#""port":2425,"online":true"#),
            ("70656572", "ff"),
            ("70656572", "0a"),
            ("192.0.2.1", "0.0.0.0"),
            ("ascii", "legacy"),
            ("hello", "你好"),
            ("hello", r#"\u0000"#),
            (r#","request_ack":true"#, ""),
            (r#""request_ack":true"#, r#""request_ack":"true""#),
            (r#""body":"hello""#, r#""body":"hello","body":"other""#),
            (r#""request_id":"r""#, r#""request_id":"bad id""#),
            (r#""kind":"request""#, r#""kind":"event""#),
        ] {
            assert_eq!(
                decode_text_request(good.replace(from, to).as_bytes()).err(),
                Some(ProtocolError::InvalidFrame)
            );
        }
        let array = good.replace(
            r#"{"interface_scope":7,"ipv4":"192.0.2.1","port":2425,"name_hex":"70656572","host_hex":"686f7374"}"#,
            r#"[7,"192.0.2.1",2425,"70656572","686f7374"]"#,
        );
        assert!(decode_text_request(array.as_bytes()).is_err());
    }

    #[test]
    fn send_acceptance_preserves_id_and_matches_session() {
        let id = MessageId {
            session: u64::MAX,
            sequence: u64::MAX,
        };
        let outcome = TextOutcome::Success(id);
        let payload = encode_send_response("s", outcome).unwrap();
        assert_eq!(
            payload,
            br#"{"v":1,"kind":"response","request_id":"s","ok":true,"result":{"session":"18446744073709551615","sequence":"18446744073709551615"}}"#
        );
        assert_eq!(decode_send_response(&payload, "s", u64::MAX), Ok(outcome));
        assert!(decode_send_response(&payload, "s", 1).is_err());
        assert!(decode_send_response(&payload, "wrong", u64::MAX).is_err());
        assert!(decode_status_response(&payload, "s").is_err());
        let failure = TextOutcome::Failure(ErrorCode::ResourceLimit);
        let payload = encode_send_response("s", failure).unwrap();
        assert_eq!(decode_send_response(&payload, "s", 1), Ok(failure));
        assert!(decode_send_response(&payload, "s", 0).is_err());
    }

    #[test]
    fn strict_response_exclusive_result_and_error() {
        let good = r#"{"v":1,"kind":"response","request_id":"r","ok":true,"result":{"session":"1","sequence":"2"}}"#;
        for (from, to) in [
            (r#""sequence":"2""#, r#""sequence":"0""#),
            (r#""sequence":"2""#, r#""sequence":"02""#),
            (r#""sequence":"2""#, r#""sequence":"18446744073709551616""#),
            (r#""sequence":"2""#, r#""sequence":2"#),
            (r#""sequence":"2""#, r#""sequence":"2","packet_number":2"#),
            (r#""ok":true"#, r#""ok":false"#),
            (r#""ok":true"#, r#""ok":true,"error":null"#),
            (r#"{"session":"1","sequence":"2"}"#, "null"),
            (r#"{"session":"1","sequence":"2"}"#, r#"["1","2"]"#),
        ] {
            assert!(decode_send_response(good.replace(from, to).as_bytes(), "r", 1).is_err());
        }
        let zero = TextOutcome::Success(MessageId {
            session: 1,
            sequence: 0,
        });
        assert!(encode_send_response("r", zero).is_err());
    }

    #[test]
    fn version_frame_and_legacy_isolation() {
        let payload = encode_text_request("r", &TextCommand::Send(send())).unwrap();
        assert!(super::super::decode_request(&payload).is_err());
        let legacy = super::super::encode_request("r", "status").unwrap();
        assert!(decode_text_request(&legacy).is_err());
        let wrong = String::from_utf8(payload)
            .unwrap()
            .replace(r#""v":1"#, r#""v":2"#);
        assert_eq!(
            decode_text_request(wrong.as_bytes()).err(),
            Some(ProtocolError::UnsupportedVersion)
        );
        assert!(decode_text_request(&vec![b' '; super::super::MAX_FRAME + 1]).is_err());
        assert!(encode_text_request("bad id", &TextCommand::Status).is_err());
        let status =
            r#"{"v":1,"kind":"request","request_id":"r","method":"text_status","params":[]}"#;
        assert!(decode_text_request(status.as_bytes()).is_err());
    }
}
