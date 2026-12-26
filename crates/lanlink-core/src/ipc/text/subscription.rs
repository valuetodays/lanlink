//! Explicit text subscription acknowledgement and epoch-bound event decoding.
//! This codec neither registers a subscriber nor authorizes access.
use super::events::{TextEvent, decode_text_event};
use super::{TextOutcome, counter, counter_string, decode_result, encode_result};
use crate::ipc::{ProtocolError, identifier, object};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextSubscription {
    subscription_id: String,
    session: u64,
}

impl TextSubscription {
    pub fn new(subscription_id: String, session: u64) -> Result<Self, ProtocolError> {
        if !identifier(&subscription_id) || session == 0 {
            return Err(ProtocolError::InvalidFrame);
        }
        Ok(Self {
            subscription_id,
            session,
        })
    }

    pub fn subscription_id(&self) -> &str {
        &self.subscription_id
    }

    pub fn session(&self) -> u64 {
        self.session
    }

    /// Decode only events belonging to this accepted subscription and epoch.
    /// This does not enforce ordering, authorize clients or perform I/O.
    pub fn decode_event(&self, payload: &[u8]) -> Result<TextEvent, ProtocolError> {
        decode_text_event(payload, &self.subscription_id, self.session)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SubscriptionBody {
    subscription_id: String,
    session: String,
}

pub fn encode_subscribe_response(
    request_id: &str,
    outcome: TextOutcome<TextSubscription>,
) -> Result<Vec<u8>, ProtocolError> {
    let wire = match outcome {
        TextOutcome::Failure(code) => TextOutcome::Failure(code),
        TextOutcome::Success(subscription) => TextOutcome::Success(SubscriptionBody {
            subscription_id: subscription.subscription_id,
            session: counter_string(subscription.session)?,
        }),
    };
    encode_result(request_id, wire)
}

pub fn decode_subscribe_response(
    payload: &[u8],
    expected_request_id: &str,
    expected_session: u64,
) -> Result<TextOutcome<TextSubscription>, ProtocolError> {
    if expected_session == 0 {
        return Err(ProtocolError::InvalidFrame);
    }
    match decode_result(payload, expected_request_id)? {
        TextOutcome::Failure(code) => Ok(TextOutcome::Failure(code)),
        TextOutcome::Success(raw) => {
            let body: SubscriptionBody = object(raw.get().as_bytes())?;
            let session = counter(&body.session)?;
            if session != expected_session {
                return Err(ProtocolError::InvalidFrame);
            }
            Ok(TextOutcome::Success(TextSubscription::new(
                body.subscription_id,
                session,
            )?))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::text::events::{TextEventData, TextSendStatusEvent, encode_text_event};
    use crate::ipc::text::{TextCommand, decode_text_request, encode_text_request};
    use crate::ipc::{ErrorCode, MAX_FRAME, decode_request, encode_request, subscription};
    use crate::text_send::{MessageId, SendStatus};

    #[test]
    fn explicit_request_and_max_epoch_round_trip() {
        let command = TextCommand::Subscribe { session: u64::MAX };
        let payload = encode_text_request("r-1", &command).unwrap();
        assert_eq!(
            payload,
            br#"{"v":1,"kind":"request","request_id":"r-1","method":"text_subscribe","params":{"session":"18446744073709551615"}}"#
        );
        let decoded = decode_text_request(&payload).unwrap();
        assert_eq!(decoded.request_id, "r-1");
        assert!(decoded.command == command);
        assert!(decode_request(&payload).is_err());
        assert!(decode_text_request(&encode_request("r", "subscribe").unwrap()).is_err());
        assert!(encode_text_request("r", &TextCommand::Subscribe { session: 0 }).is_err());
        assert!(encode_text_request("bad id", &command).is_err());
    }

    #[test]
    fn strict_subscribe_request_params() {
        let good = r#"{"v":1,"kind":"request","request_id":"r","method":"text_subscribe","params":{"session":"1"}}"#;
        for (from, to) in [
            (r#"{"session":"1"}"#, "{}"),
            (r#"{"session":"1"}"#, r#"["1"]"#),
            (r#"{"session":"1"}"#, "null"),
            (r#""session":"1""#, r#""session":1"#),
            (r#""session":"1""#, r#""session":"0""#),
            (r#""session":"1""#, r#""session":"+1""#),
            (r#""session":"1""#, r#""session":"01""#),
            (r#""session":"1""#, r#""session":"18446744073709551616""#),
            (r#""session":"1""#, r#""session":"1","session":"2""#),
            (r#""session":"1""#, r#""session":"1","history":true"#),
            ("text_subscribe", "subscribe"),
        ] {
            assert_eq!(
                decode_text_request(good.replace(from, to).as_bytes()).err(),
                Some(ProtocolError::InvalidFrame)
            );
        }
        let wrong = good.replace(r#""v":1"#, r#""v":2"#);
        assert_eq!(
            decode_text_request(wrong.as_bytes()).err(),
            Some(ProtocolError::UnsupportedVersion)
        );
    }

    #[test]
    fn subscribe_ack_is_bound_to_request_and_session() {
        let accepted = TextSubscription::new("s-1".into(), u64::MAX).unwrap();
        let payload =
            encode_subscribe_response("r-1", TextOutcome::Success(accepted.clone())).unwrap();
        assert_eq!(
            payload,
            br#"{"v":1,"kind":"response","request_id":"r-1","ok":true,"result":{"subscription_id":"s-1","session":"18446744073709551615"}}"#
        );
        assert_eq!(
            decode_subscribe_response(&payload, "r-1", u64::MAX),
            Ok(TextOutcome::Success(accepted))
        );
        assert!(decode_subscribe_response(&payload, "r-2", u64::MAX).is_err());
        assert!(decode_subscribe_response(&payload, "r-1", 1).is_err());
        assert!(decode_subscribe_response(&payload, "r-1", 0).is_err());
        // A legacy subscription ACK cannot be silently upgraded.
        assert!(subscription::decode_ack(&payload, "r-1").is_err());
        let legacy = subscription::encode_ack(
            "r-1",
            subscription::SubscribeOutcome::Accepted("s-1".into()),
        )
        .unwrap();
        assert!(decode_subscribe_response(&legacy, "r-1", u64::MAX).is_err());
    }

    #[test]
    fn failure_remains_explicit_and_correlated() {
        for code in [
            ErrorCode::AccessDenied,
            ErrorCode::ResourceLimit,
            ErrorCode::SubscriptionOverflow,
            ErrorCode::NotRunning,
        ] {
            let payload = encode_subscribe_response("r", TextOutcome::Failure(code)).unwrap();
            assert_eq!(
                decode_subscribe_response(&payload, "r", 1),
                Ok(TextOutcome::Failure(code))
            );
            assert!(decode_subscribe_response(&payload, "other", 1).is_err());
            assert!(decode_subscribe_response(&payload, "r", 0).is_err());
        }
        let invalid =
            encode_subscribe_response("bad id", TextOutcome::Failure(ErrorCode::AccessDenied));
        assert!(invalid.is_err());
    }

    #[test]
    fn strict_ack_and_constructor_boundaries() {
        let good = r#"{"v":1,"kind":"response","request_id":"r","ok":true,"result":{"subscription_id":"s","session":"1"}}"#;
        for (from, to) in [
            (r#""session":"1""#, r#""session":1"#),
            (r#""session":"1""#, r#""session":"0""#),
            (r#""session":"1""#, r#""session":"01""#),
            (r#""session":"1""#, r#""session":"1","session":"2""#),
            (r#","session":"1""#, ""),
            (r#""subscription_id":"s""#, r#""subscription_id":"""#),
            (r#""subscription_id":"s""#, r#""subscription_id":"bad id""#),
            (
                r#""subscription_id":"s""#,
                r#""subscription_id":"s","history":true"#,
            ),
            (r#""ok":true"#, r#""ok":true,"error":null"#),
            (r#""ok":true"#, r#""ok":false"#),
            (r#"{"subscription_id":"s","session":"1"}"#, "null"),
            (r#"{"subscription_id":"s","session":"1"}"#, r#"["s","1"]"#),
        ] {
            assert!(decode_subscribe_response(good.replace(from, to).as_bytes(), "r", 1).is_err());
        }
        assert!(TextSubscription::new("s".into(), 0).is_err());
        assert!(TextSubscription::new("s".repeat(64), 1).is_ok());
        assert!(TextSubscription::new("s".repeat(65), 1).is_err());
        assert!(decode_subscribe_response(&vec![b' '; MAX_FRAME + 1], "r", 1).is_err());
        assert!(decode_subscribe_response(b"\xff", "r", 1).is_err());
    }

    #[test]
    fn accepted_subscription_decodes_only_its_own_text_events() {
        let binding = TextSubscription::new("s-1".into(), 7).unwrap();
        assert_eq!(binding.subscription_id(), "s-1");
        assert_eq!(binding.session(), 7);
        let data = TextEventData::SendStatus(TextSendStatusEvent {
            id: MessageId {
                session: 7,
                sequence: 1,
            },
            status: SendStatus::OutcomeUnknown,
        });
        let wire = encode_text_event("s-1", "e-1", &data).unwrap();
        assert!(binding.decode_event(&wire).unwrap().data == data);
        let other = TextSubscription::new("s-2".into(), 7).unwrap();
        assert!(other.decode_event(&wire).is_err());
        let later = TextSubscription::new("s-1".into(), 8).unwrap();
        assert!(later.decode_event(&wire).is_err());
        let legacy = subscription::encode_event("s-1", "e-1", "fixture").unwrap();
        assert!(binding.decode_event(&legacy).is_err());
    }
}
