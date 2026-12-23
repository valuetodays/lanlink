//! Strict v1 subscription acknowledgement and synthetic-event wire codec.
use super::{
    ErrorBody, ErrorCode, ProtocolError, ResponseIn, VERSION, encode, identifier, object, version,
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

/// Bound the decoded UTF-8 text before serialization (JSON escaping can expand it).
pub const MAX_FIXTURE_TEXT_BYTES: usize = 8192;

#[derive(Debug, Eq, PartialEq)]
pub enum SubscribeOutcome {
    Accepted(String),
    Failure(ErrorCode),
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SubscriptionBody {
    subscription_id: String,
}

#[derive(Serialize)]
struct SubscribeResponse<'a> {
    v: u64,
    kind: &'static str,
    request_id: &'a str,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<SubscriptionBody>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<ErrorBody>,
}

pub fn encode_ack(request_id: &str, outcome: SubscribeOutcome) -> Result<Vec<u8>, ProtocolError> {
    if !identifier(request_id) {
        return Err(ProtocolError::InvalidFrame);
    }
    let (result, error) = match outcome {
        SubscribeOutcome::Accepted(subscription_id) => {
            if !identifier(&subscription_id) {
                return Err(ProtocolError::InvalidFrame);
            }
            (Some(SubscriptionBody { subscription_id }), None)
        }
        SubscribeOutcome::Failure(code) => (None, Some(ErrorBody { code })),
    };
    encode(&SubscribeResponse {
        v: VERSION,
        kind: "response",
        request_id,
        ok: result.is_some(),
        result,
        error,
    })
}

pub fn decode_ack(
    payload: &[u8],
    expected_request_id: &str,
) -> Result<SubscribeOutcome, ProtocolError> {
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
            let body: SubscriptionBody = object(result.get().as_bytes())?;
            if !identifier(&body.subscription_id) {
                return Err(ProtocolError::InvalidFrame);
            }
            Ok(SubscribeOutcome::Accepted(body.subscription_id))
        }
        (false, None, Some(error)) => {
            let body: ErrorBody = object(error.get().as_bytes())?;
            Ok(SubscribeOutcome::Failure(body.code))
        }
        _ => Err(ProtocolError::InvalidFrame),
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct FixtureEvent {
    pub subscription_id: String,
    pub event_id: String,
    pub text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EventIn {
    v: u64,
    kind: String,
    subscription_id: String,
    event_id: String,
    #[serde(rename = "type")]
    event_type: String,
    data: Box<RawValue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FixtureData {
    text: String,
}

#[derive(Serialize)]
struct EventOut<'a> {
    v: u64,
    kind: &'static str,
    subscription_id: &'a str,
    event_id: &'a str,
    #[serde(rename = "type")]
    event_type: &'static str,
    data: FixtureDataOut<'a>,
}

#[derive(Serialize)]
struct FixtureDataOut<'a> {
    text: &'a str,
}

pub fn encode_event(
    subscription_id: &str,
    event_id: &str,
    text: &str,
) -> Result<Vec<u8>, ProtocolError> {
    if !identifier(subscription_id) || !identifier(event_id) || text.len() > MAX_FIXTURE_TEXT_BYTES
    {
        return Err(ProtocolError::InvalidFrame);
    }
    encode(&EventOut {
        v: VERSION,
        kind: "event",
        subscription_id,
        event_id,
        event_type: "fixture.message",
        data: FixtureDataOut { text },
    })
}

pub fn decode_event(
    payload: &[u8],
    expected_subscription_id: &str,
) -> Result<FixtureEvent, ProtocolError> {
    let event: EventIn = object(payload)?;
    version(event.v)?;
    if event.kind != "event"
        || event.event_type != "fixture.message"
        || !identifier(&event.subscription_id)
        || event.subscription_id != expected_subscription_id
        || !identifier(&event.event_id)
    {
        return Err(ProtocolError::InvalidFrame);
    }
    let data: FixtureData = object(event.data.get().as_bytes())?;
    if data.text.len() > MAX_FIXTURE_TEXT_BYTES {
        return Err(ProtocolError::InvalidFrame);
    }
    Ok(FixtureEvent {
        subscription_id: event.subscription_id,
        event_id: event.event_id,
        text: data.text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ack_and_terminal_error_are_correlated() {
        let accepted = encode_ack("r-1", SubscribeOutcome::Accepted("s-1".into())).unwrap();
        assert_eq!(
            accepted,
            br#"{"v":1,"kind":"response","request_id":"r-1","ok":true,"result":{"subscription_id":"s-1"}}"#
        );
        assert_eq!(
            decode_ack(&accepted, "r-1"),
            Ok(SubscribeOutcome::Accepted("s-1".into()))
        );
        assert_eq!(
            decode_ack(&accepted, "r-2"),
            Err(ProtocolError::InvalidFrame)
        );
        let overflow = encode_ack(
            "r-1",
            SubscribeOutcome::Failure(ErrorCode::SubscriptionOverflow),
        )
        .unwrap();
        assert_eq!(
            decode_ack(&overflow, "r-1"),
            Ok(SubscribeOutcome::Failure(ErrorCode::SubscriptionOverflow))
        );
        assert!(encode_ack("bad id", SubscribeOutcome::Accepted("s-1".into())).is_err());
        assert!(encode_ack("r-1", SubscribeOutcome::Accepted("".into())).is_err());
    }

    #[test]
    fn rejects_ambiguous_or_malformed_ack() {
        for payload in [
            r#"{"v":1,"kind":"response","request_id":"r","ok":true,"result":{"subscription_id":"s"},"error":null}"#,
            r#"{"v":1,"kind":"response","request_id":"r","ok":false,"result":null,"error":{"code":"INTERNAL"}}"#,
            r#"{"v":1,"kind":"response","request_id":"r","ok":true,"result":["s"]}"#,
            r#"{"v":1,"kind":"response","request_id":"r","ok":true,"result":{"subscription_id":"s","subscription_id":"t"}}"#,
            r#"{"v":1,"kind":"response","request_id":"r","ok":true,"result":{"state":"running"}}"#,
        ] {
            assert_eq!(
                decode_ack(payload.as_bytes(), "r"),
                Err(ProtocolError::InvalidFrame)
            );
        }
    }

    #[test]
    fn event_round_trip_and_byte_bounds() {
        let payload = encode_event("s-1", "e-1", "合成\n\"text\"").unwrap();
        assert_eq!(
            decode_event(&payload, "s-1").unwrap(),
            FixtureEvent {
                subscription_id: "s-1".into(),
                event_id: "e-1".into(),
                text: "合成\n\"text\"".into()
            }
        );
        assert!(decode_event(&payload, "s-2").is_err());
        assert!(encode_event("", "e", "fixture").is_err());
        assert!(encode_event("s", "bad id", "fixture").is_err());
        let maximum = "\u{0000}".repeat(MAX_FIXTURE_TEXT_BYTES);
        let payload = encode_event("s", "e", &maximum).unwrap();
        assert_eq!(decode_event(&payload, "s").unwrap().text, maximum);
        assert!(encode_event("s", "e", &"x".repeat(MAX_FIXTURE_TEXT_BYTES + 1)).is_err());
    }

    #[test]
    fn rejects_invalid_event_shape_and_version() {
        for payload in [
            r#"{"v":1,"kind":"event","subscription_id":"s","event_id":"e","type":"fixture.message","data":{"text":"a","text":"b"}}"#,
            r#"{"v":1,"kind":"event","subscription_id":"s","event_id":"e","type":"fixture.message","data":["a"]}"#,
            r#"{"v":1,"kind":"event","subscription_id":"s","event_id":"e","type":"message","data":{"text":"a"}}"#,
            r#"{"v":1,"kind":"event","subscription_id":"s","event_id":"e","type":"fixture.message","data":{"text":"a","path":"b"}}"#,
        ] {
            assert_eq!(
                decode_event(payload.as_bytes(), "s"),
                Err(ProtocolError::InvalidFrame)
            );
        }
        let payload = br#"{"v":2,"kind":"event","subscription_id":"s","event_id":"e","type":"fixture.message","data":{"text":"a"}}"#;
        assert_eq!(
            decode_event(payload, "s"),
            Err(ProtocolError::UnsupportedVersion)
        );
        assert!(decode_event(b"\xff", "s").is_err());
    }
}
