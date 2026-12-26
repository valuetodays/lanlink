//! Typed text event payloads. Encoding does not publish or authorize events.
use super::{KeyWire, WireEncoding, counter, counter_string, valid_text_peer};
use crate::ipc::{ProtocolError, VERSION, encode, identifier, object, version};
use crate::ipmsg_text::{TextEncoding, TextEnvelope, TextPayload};
use crate::peer_table::PeerKey;
use crate::text_send::{MessageId, SendStatus};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

/// Received legacy wire number is scoped to peer and session, not a local
/// MessageId or permanent deduplication key. No Debug: private text.
#[derive(Eq, PartialEq)]
pub struct TextReceivedEvent {
    pub session: u64,
    pub peer: PeerKey,
    pub packet_number: u32,
    pub encoding: TextEncoding,
    pub body: String,
    pub request_ack: bool,
}

/// ACK matched is an unauthenticated claim, never a delivery/read guarantee.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TextSendStatusEvent {
    pub id: MessageId,
    pub status: SendStatus,
}

#[derive(Eq, PartialEq)]
pub enum TextEventData {
    Received(TextReceivedEvent),
    SendStatus(TextSendStatusEvent),
}

#[derive(Eq, PartialEq)]
pub struct TextEvent {
    pub subscription_id: String,
    pub event_id: String,
    pub data: TextEventData,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ReceivedBody<P, B> {
    session: String,
    peer: P,
    packet_number: u32,
    encoding: WireEncoding,
    body: B,
    request_ack: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum WireSendStatus {
    Queued,
    Submitting,
    WaitingForAck,
    AckMatched,
    SentWithoutAck,
    LocalFailure,
    ExpiredUnsent,
    CancelledUnsent,
    OutcomeUnknown,
}

impl From<SendStatus> for WireSendStatus {
    fn from(status: SendStatus) -> Self {
        match status {
            SendStatus::Queued => Self::Queued,
            SendStatus::Submitting => Self::Submitting,
            SendStatus::WaitingForAck => Self::WaitingForAck,
            SendStatus::AckMatched => Self::AckMatched,
            SendStatus::SentWithoutAck => Self::SentWithoutAck,
            SendStatus::LocalFailure => Self::LocalFailure,
            SendStatus::ExpiredUnsent => Self::ExpiredUnsent,
            SendStatus::CancelledUnsent => Self::CancelledUnsent,
            SendStatus::OutcomeUnknown => Self::OutcomeUnknown,
        }
    }
}

impl From<WireSendStatus> for SendStatus {
    fn from(status: WireSendStatus) -> Self {
        match status {
            WireSendStatus::Queued => Self::Queued,
            WireSendStatus::Submitting => Self::Submitting,
            WireSendStatus::WaitingForAck => Self::WaitingForAck,
            WireSendStatus::AckMatched => Self::AckMatched,
            WireSendStatus::SentWithoutAck => Self::SentWithoutAck,
            WireSendStatus::LocalFailure => Self::LocalFailure,
            WireSendStatus::ExpiredUnsent => Self::ExpiredUnsent,
            WireSendStatus::CancelledUnsent => Self::CancelledUnsent,
            WireSendStatus::OutcomeUnknown => Self::OutcomeUnknown,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct StatusBody {
    session: String,
    sequence: String,
    status: WireSendStatus,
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

#[derive(Serialize)]
struct EventOut<'a, T> {
    v: u64,
    kind: &'static str,
    subscription_id: &'a str,
    event_id: &'a str,
    #[serde(rename = "type")]
    event_type: &'static str,
    data: T,
}

fn validate_received(received: &TextReceivedEvent) -> Result<(), ProtocolError> {
    if received.session == 0 || !valid_text_peer(&received.peer) {
        return Err(ProtocolError::InvalidFrame);
    }
    let sender_name =
        std::str::from_utf8(&received.peer.sender_name).map_err(|_| ProtocolError::InvalidFrame)?;
    let sender_host =
        std::str::from_utf8(&received.peer.sender_host).map_err(|_| ProtocolError::InvalidFrame)?;
    // An inbound record carries the actual remote identity, so unlike a
    // send request we can check the complete canonical envelope here.
    TextEnvelope {
        packet_number: received.packet_number,
        sender_name,
        sender_host,
        encoding: received.encoding,
        payload: TextPayload::Message {
            body: &received.body,
            request_ack: received.request_ack,
        },
    }
    .encode()
    .map_err(|_| ProtocolError::InvalidFrame)?;
    Ok(())
}

pub fn encode_text_event(
    subscription_id: &str,
    event_id: &str,
    data: &TextEventData,
) -> Result<Vec<u8>, ProtocolError> {
    if !identifier(subscription_id) || !identifier(event_id) {
        return Err(ProtocolError::InvalidFrame);
    }
    match data {
        TextEventData::Received(received) => {
            validate_received(received)?;
            encode(&EventOut {
                v: VERSION,
                kind: "event",
                subscription_id,
                event_id,
                event_type: "text.received",
                data: ReceivedBody {
                    session: counter_string(received.session)?,
                    peer: KeyWire::from(&received.peer),
                    packet_number: received.packet_number,
                    encoding: received.encoding.into(),
                    body: received.body.as_str(),
                    request_ack: received.request_ack,
                },
            })
        }
        TextEventData::SendStatus(status) => encode(&EventOut {
            v: VERSION,
            kind: "event",
            subscription_id,
            event_id,
            event_type: "text.send_status",
            data: StatusBody {
                session: counter_string(status.id.session)?,
                sequence: counter_string(status.id.sequence)?,
                status: status.status.into(),
            },
        }),
    }
}

/// A text subscription is explicitly bound to one epoch. A different epoch
/// is not silently adopted. The caller still owns event ordering, capacity
/// and correlation with accepted local sends; this is only a codec.
pub fn decode_text_event(
    payload: &[u8],
    expected_subscription_id: &str,
    expected_session: u64,
) -> Result<TextEvent, ProtocolError> {
    let event: EventIn = object(payload)?;
    version(event.v)?;
    if expected_session == 0
        || event.kind != "event"
        || !identifier(&event.subscription_id)
        || event.subscription_id != expected_subscription_id
        || !identifier(&event.event_id)
    {
        return Err(ProtocolError::InvalidFrame);
    }
    let data = match event.event_type.as_str() {
        "text.received" => {
            let body: ReceivedBody<Box<RawValue>, String> = object(event.data.get().as_bytes())?;
            let session = counter(&body.session)?;
            if session != expected_session {
                return Err(ProtocolError::InvalidFrame);
            }
            let received = TextReceivedEvent {
                session,
                peer: object::<KeyWire>(body.peer.get().as_bytes())?.into_key()?,
                packet_number: body.packet_number,
                encoding: body.encoding.into(),
                body: body.body,
                request_ack: body.request_ack,
            };
            validate_received(&received)?;
            TextEventData::Received(received)
        }
        "text.send_status" => {
            let body: StatusBody = object(event.data.get().as_bytes())?;
            let session = counter(&body.session)?;
            if session != expected_session {
                return Err(ProtocolError::InvalidFrame);
            }
            TextEventData::SendStatus(TextSendStatusEvent {
                id: MessageId {
                    session,
                    sequence: counter(&body.sequence)?,
                },
                status: body.status.into(),
            })
        }
        _ => return Err(ProtocolError::InvalidFrame),
    };
    Ok(TextEvent {
        subscription_id: event.subscription_id,
        event_id: event.event_id,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::{MAX_FRAME, peer_events, subscription};
    use crate::ipmsg_discovery::MAX_DATAGRAM_BYTES;
    use std::net::{Ipv4Addr, SocketAddrV4};

    fn received() -> TextReceivedEvent {
        TextReceivedEvent {
            session: u64::MAX,
            peer: PeerKey {
                interface_scope: 7,
                endpoint: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 2425),
                sender_name: b"peer".to_vec(),
                sender_host: b"host".to_vec(),
            },
            packet_number: u32::MAX,
            encoding: TextEncoding::Utf8,
            body: "hello:你好\nnext\tline".into(),
            request_ack: true,
        }
    }

    #[test]
    fn received_round_trip_preserves_remote_number_and_content() {
        for (number, encoding, body, ack) in [
            (u32::MAX, TextEncoding::Utf8, "hello:你好\nnext\tline", true),
            (0, TextEncoding::Ascii, "hello:world", false),
        ] {
            let mut value = received();
            value.packet_number = number;
            value.encoding = encoding;
            value.body = body.into();
            value.request_ack = ack;
            let data = TextEventData::Received(value);
            let wire = encode_text_event("sub-1", "event-1", &data).unwrap();
            let event = decode_text_event(&wire, "sub-1", u64::MAX).unwrap();
            assert_eq!(event.subscription_id, "sub-1");
            assert_eq!(event.event_id, "event-1");
            assert!(event.data == data);
            assert!(decode_text_event(&wire, "sub-2", u64::MAX).is_err());
            assert!(decode_text_event(&wire, "sub-1", 1).is_err());
            assert!(decode_text_event(&wire, "sub-1", 0).is_err());
            assert!(subscription::decode_event(&wire, "sub-1").is_err());
            assert!(peer_events::decode_peer_event(&wire, "sub-1").is_err());
        }
    }

    #[test]
    fn all_send_statuses_are_distinct_and_lossless() {
        for (status, wire_status) in [
            (SendStatus::Queued, "queued"),
            (SendStatus::Submitting, "submitting"),
            (SendStatus::WaitingForAck, "waiting_for_ack"),
            (SendStatus::AckMatched, "ack_matched"),
            (SendStatus::SentWithoutAck, "sent_without_ack"),
            (SendStatus::LocalFailure, "local_failure"),
            (SendStatus::ExpiredUnsent, "expired_unsent"),
            (SendStatus::CancelledUnsent, "cancelled_unsent"),
            (SendStatus::OutcomeUnknown, "outcome_unknown"),
        ] {
            let data = TextEventData::SendStatus(TextSendStatusEvent {
                id: MessageId {
                    session: u64::MAX,
                    sequence: u64::MAX,
                },
                status,
            });
            let wire = encode_text_event("s", "e", &data).unwrap();
            let event = decode_text_event(&wire, "s", u64::MAX).unwrap();
            assert!(event.data == data);
            let json: serde_json::Value = serde_json::from_slice(&wire).unwrap();
            assert_eq!(json["data"]["status"].as_str(), Some(wire_status));
            assert!(decode_text_event(&wire, "s", 1).is_err());
            assert!(subscription::decode_event(&wire, "s").is_err());
            assert!(peer_events::decode_peer_event(&wire, "s").is_err());
        }
        let data = TextEventData::SendStatus(TextSendStatusEvent {
            id: MessageId {
                session: 1,
                sequence: 2,
            },
            status: SendStatus::OutcomeUnknown,
        });
        assert_eq!(
            encode_text_event("s", "e", &data).unwrap(),
            br#"{"v":1,"kind":"event","subscription_id":"s","event_id":"e","type":"text.send_status","data":{"session":"1","sequence":"2","status":"outcome_unknown"}}"#
        );
    }

    #[test]
    fn received_body_and_identity_bounds() {
        for body in ["", "a\0b", "a\rb", "a\u{7f}b"] {
            let mut value = received();
            value.body = body.into();
            assert!(encode_text_event("s", "e", &TextEventData::Received(value)).is_err());
        }
        let mut value = received();
        value.encoding = TextEncoding::Ascii;
        assert!(encode_text_event("s", "e", &TextEventData::Received(value)).is_err());
        let mut value = received();
        value.encoding = TextEncoding::Ascii;
        value.peer.sender_name = "你好".as_bytes().to_vec();
        value.body = "hello".into();
        assert!(encode_text_event("s", "e", &TextEventData::Received(value)).is_err());
        // ASCII header: 1:4294967295:peer:host:288: plus one NUL.
        let overhead = b"1:4294967295:peer:host:288:\0".len();
        let mut value = received();
        value.encoding = TextEncoding::Ascii;
        value.body = "\t".repeat(MAX_DATAGRAM_BYTES - overhead);
        let data = TextEventData::Received(value);
        let wire = encode_text_event("s", "e", &data).unwrap();
        assert!(decode_text_event(&wire, "s", u64::MAX).unwrap().data == data);
        let mut value = received();
        value.encoding = TextEncoding::Ascii;
        value.body = "a".repeat(MAX_DATAGRAM_BYTES - overhead + 1);
        assert!(encode_text_event("s", "e", &TextEventData::Received(value)).is_err());
        let mut value = received();
        value.peer.interface_scope = 0;
        assert!(encode_text_event("s", "e", &TextEventData::Received(value)).is_err());
        let mut value = received();
        value.peer.sender_name = vec![0xff];
        assert!(encode_text_event("s", "e", &TextEventData::Received(value)).is_err());
    }

    #[test]
    fn strict_received_decoder() {
        let good = r#"{"v":1,"kind":"event","subscription_id":"s","event_id":"e","type":"text.received","data":{"session":"1","peer":{"interface_scope":7,"ipv4":"192.0.2.1","port":2425,"name_hex":"70656572","host_hex":"686f7374"},"packet_number":0,"encoding":"ascii","body":"hello","request_ack":false}}"#;
        assert!(decode_text_event(good.as_bytes(), "s", 1).is_ok());
        for (from, to) in [
            (r#""session":"1""#, r#""session":1"#),
            (r#""session":"1""#, r#""session":"01""#),
            (r#""session":"1""#, r#""session":"0""#),
            (r#""packet_number":0"#, r#""packet_number":4294967296"#),
            (r#""packet_number":0"#, r#""packet_number":"0""#),
            (r#""packet_number":0"#, r#""packet_number":-1"#),
            (
                r#""packet_number":0"#,
                r#""packet_number":0,"sequence":"2""#,
            ),
            (r#""interface_scope":7"#, r#""interface_scope":0"#),
            (r#""port":2425"#, r#""port":0"#),
            (r#""port":2425"#, r#""port":2425,"port":2426"#),
            ("70656572", "ff"),
            ("hello", "你好"),
            ("hello", r#"\u0000"#),
            ("ascii", "legacy"),
            (r#","request_ack":false"#, ""),
            (r#""body":"hello""#, r#""body":"hello","body":"other""#),
        ] {
            assert_eq!(
                decode_text_event(good.replace(from, to).as_bytes(), "s", 1).err(),
                Some(ProtocolError::InvalidFrame)
            );
        }
        let array = good.replace(
            r#"{"interface_scope":7,"ipv4":"192.0.2.1","port":2425,"name_hex":"70656572","host_hex":"686f7374"}"#,
            r#"[7,"192.0.2.1",2425,"70656572","686f7374"]"#,
        );
        assert!(decode_text_event(array.as_bytes(), "s", 1).is_err());
    }

    #[test]
    fn strict_status_decoder_and_outcomes() {
        let good = r#"{"v":1,"kind":"event","subscription_id":"s","event_id":"e","type":"text.send_status","data":{"session":"1","sequence":"2","status":"ack_matched"}}"#;
        assert!(decode_text_event(good.as_bytes(), "s", 1).is_ok());
        for (from, to) in [
            (r#""sequence":"2""#, r#""sequence":"0""#),
            (r#""sequence":"2""#, r#""sequence":"02""#),
            (r#""sequence":"2""#, r#""sequence":2"#),
            (r#""sequence":"2""#, r#""sequence":"18446744073709551616""#),
            (r#""sequence":"2""#, r#""sequence":"2","packet_number":2"#),
            (r#""sequence":"2""#, r#""sequence":"2","sequence":"3""#),
            ("ack_matched", "delivered"),
            ("ack_matched", "read"),
            (
                r#"{"session":"1","sequence":"2","status":"ack_matched"}"#,
                "null",
            ),
            (
                r#"{"session":"1","sequence":"2","status":"ack_matched"}"#,
                r#"["1","2","ack_matched"]"#,
            ),
            ("text.send_status", "text.received"),
        ] {
            assert!(decode_text_event(good.replace(from, to).as_bytes(), "s", 1).is_err());
        }
        for (session, sequence) in [(0, 1), (1, 0)] {
            let data = TextEventData::SendStatus(TextSendStatusEvent {
                id: MessageId { session, sequence },
                status: SendStatus::Queued,
            });
            assert!(encode_text_event("s", "e", &data).is_err());
        }
    }

    #[test]
    fn event_envelope_version_and_legacy_isolation() {
        let data = TextEventData::Received(received());
        assert!(encode_text_event("bad id", "e", &data).is_err());
        assert!(encode_text_event("s", "", &data).is_err());
        let wire = encode_text_event("s", "e", &data).unwrap();
        let good = String::from_utf8(wire).unwrap();
        for (from, to) in [
            (r#""kind":"event""#, r#""kind":"request""#),
            (r#""event_id":"e""#, r#""event_id":"bad id""#),
            (r#""event_id":"e""#, r#""event_id":"e","event_id":"f""#),
            ("text.received", "fixture.message"),
        ] {
            assert!(decode_text_event(good.replace(from, to).as_bytes(), "s", u64::MAX).is_err());
        }
        let wrong_version = good.replace(r#""v":1"#, r#""v":2"#);
        assert_eq!(
            decode_text_event(wrong_version.as_bytes(), "s", u64::MAX).err(),
            Some(ProtocolError::UnsupportedVersion)
        );
        let legacy = subscription::encode_event("s", "e", "fixture").unwrap();
        assert!(decode_text_event(&legacy, "s", u64::MAX).is_err());
        assert!(decode_text_event(&vec![b' '; MAX_FRAME + 1], "s", 1).is_err());
        assert!(decode_text_event(b"\xff", "s", 1).is_err());
    }
}
