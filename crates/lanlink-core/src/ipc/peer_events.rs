//! Peer observation change notifications. Not identities, history or row patches.
use super::users_snapshot::decode_hex;
use super::{ProtocolError, VERSION, encode, identifier, object, version};
use crate::peer_snapshot::{hex, valid_key};
use crate::peer_table::{ChangeKind, PeerChange, PeerKey};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::net::{Ipv4Addr, SocketAddrV4};

#[derive(Debug, Eq, PartialEq)]
pub struct PeerEvent {
    pub subscription_id: String,
    pub event_id: String,
    pub change: PeerChange,
}

/// A semantic transition, not a complete replica of the current peer row.
pub fn event_type(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Discovered => "peer.discovered",
        ChangeKind::Updated => "peer.updated",
        ChangeKind::Stale => "peer.stale",
        ChangeKind::Offline => "peer.offline",
        ChangeKind::Reappeared => "peer.reappeared",
        ChangeKind::Forgotten => "peer.forgotten",
    }
}

fn parse_kind(value: &str) -> Result<ChangeKind, ProtocolError> {
    match value {
        "peer.discovered" => Ok(ChangeKind::Discovered),
        "peer.updated" => Ok(ChangeKind::Updated),
        "peer.stale" => Ok(ChangeKind::Stale),
        "peer.offline" => Ok(ChangeKind::Offline),
        "peer.reappeared" => Ok(ChangeKind::Reappeared),
        "peer.forgotten" => Ok(ChangeKind::Forgotten),
        _ => Err(ProtocolError::InvalidFrame),
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct KeyWire {
    interface_scope: u32,
    ipv4: String,
    port: u16,
    name_hex: String,
    host_hex: String,
}

impl From<&PeerKey> for KeyWire {
    fn from(key: &PeerKey) -> Self {
        Self {
            interface_scope: key.interface_scope,
            ipv4: key.endpoint.ip().to_string(),
            port: key.endpoint.port(),
            name_hex: hex(&key.sender_name),
            host_hex: hex(&key.sender_host),
        }
    }
}

impl KeyWire {
    pub(super) fn into_key(self) -> Result<PeerKey, ProtocolError> {
        let ip: Ipv4Addr = self.ipv4.parse().map_err(|_| ProtocolError::InvalidFrame)?;
        if ip.to_string() != self.ipv4 {
            return Err(ProtocolError::InvalidFrame);
        }
        let key = PeerKey {
            interface_scope: self.interface_scope,
            endpoint: SocketAddrV4::new(ip, self.port),
            sender_name: decode_hex(&self.name_hex)?,
            sender_host: decode_hex(&self.host_hex)?,
        };
        if !valid_key(&key) {
            return Err(ProtocolError::InvalidFrame);
        }
        Ok(key)
    }
}

#[derive(Serialize)]
struct EventOut<'a> {
    v: u64,
    kind: &'static str,
    subscription_id: &'a str,
    event_id: &'a str,
    #[serde(rename = "type")]
    event_type: &'static str,
    data: KeyWire,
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

pub fn encode_peer_event(
    subscription_id: &str,
    event_id: &str,
    change: &PeerChange,
) -> Result<Vec<u8>, ProtocolError> {
    if !identifier(subscription_id) || !identifier(event_id) || !valid_key(&change.key) {
        return Err(ProtocolError::InvalidFrame);
    }
    encode(&EventOut {
        v: VERSION,
        kind: "event",
        subscription_id,
        event_id,
        event_type: event_type(change.kind),
        data: KeyWire::from(&change.key),
    })
}

pub fn decode_peer_event(
    payload: &[u8],
    expected_subscription_id: &str,
) -> Result<PeerEvent, ProtocolError> {
    let event: EventIn = object(payload)?;
    version(event.v)?;
    if event.kind != "event"
        || !identifier(&event.subscription_id)
        || event.subscription_id != expected_subscription_id
        || !identifier(&event.event_id)
    {
        return Err(ProtocolError::InvalidFrame);
    }
    let kind = parse_kind(&event.event_type)?;
    let key = object::<KeyWire>(event.data.get().as_bytes())?.into_key()?;
    Ok(PeerEvent {
        subscription_id: event.subscription_id,
        event_id: event.event_id,
        change: PeerChange { key, kind },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(kind: ChangeKind) -> PeerChange {
        PeerChange {
            key: PeerKey {
                interface_scope: 1,
                endpoint: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 2425),
                sender_name: vec![0xff, b'a'],
                sender_host: vec![b'\\', b'b'],
            },
            kind,
        }
    }

    #[test]
    fn all_transitions_and_maximum_key_round_trip() {
        for kind in [
            ChangeKind::Discovered,
            ChangeKind::Updated,
            ChangeKind::Stale,
            ChangeKind::Offline,
            ChangeKind::Reappeared,
            ChangeKind::Forgotten,
        ] {
            let change = change(kind);
            let payload = encode_peer_event("s-1", "e-1", &change).unwrap();
            assert_eq!(
                decode_peer_event(&payload, "s-1").unwrap(),
                PeerEvent {
                    subscription_id: "s-1".into(),
                    event_id: "e-1".into(),
                    change,
                }
            );
            assert!(super::super::subscription::decode_event(&payload, "s-1").is_err());
        }
        let mut max = change(ChangeKind::Discovered);
        max.key.sender_name = vec![0xff; 255];
        max.key.sender_host = vec![0xfe; 255];
        let payload = encode_peer_event(&"s".repeat(64), &"e".repeat(64), &max).unwrap();
        assert!(payload.len() <= super::super::MAX_FRAME);
        assert_eq!(
            decode_peer_event(&payload, &"s".repeat(64)).unwrap().change,
            max
        );
    }

    #[test]
    fn canonical_schema_and_rejects_invalid_peer_frames() {
        let valid = encode_peer_event("s", "e", &change(ChangeKind::Forgotten)).unwrap();
        assert_eq!(
            valid,
            br#"{"v":1,"kind":"event","subscription_id":"s","event_id":"e","type":"peer.forgotten","data":{"interface_scope":1,"ipv4":"192.0.2.1","port":2425,"name_hex":"ff61","host_hex":"5c62"}}"#
        );
        assert!(decode_peer_event(&valid, "wrong").is_err());
        let valid = String::from_utf8(valid).unwrap();
        for (from, to) in [
            ("peer.forgotten", "peer.unknown"),
            ("ff61", "FF61"),
            ("ff61", "f"),
            ("ff61", "00"),
            ("192.0.2.1", "0.0.0.0"),
            ("192.0.2.1", "224.0.0.1"),
            ("192.0.2.1", "192.000.2.1"),
            ("\"port\":2425", "\"port\":0"),
            ("\"port\":2425", "\"port\":2425,\"port\":2426"),
            ("\"port\":2425", "\"port\":2425,\"state\":\"offline\""),
            ("\"event_id\":\"e\"", "\"event_id\":\"bad id\""),
        ] {
            let invalid = valid.replace(from, to);
            assert_eq!(
                decode_peer_event(invalid.as_bytes(), "s"),
                Err(ProtocolError::InvalidFrame)
            );
        }
        let wrong_version = valid.replace("\"v\":1", "\"v\":2");
        assert_eq!(
            decode_peer_event(wrong_version.as_bytes(), "s"),
            Err(ProtocolError::UnsupportedVersion)
        );
        let fixture = super::super::subscription::encode_event("s", "e", "fixture").unwrap();
        assert!(decode_peer_event(&fixture, "s").is_err());
        let mut invalid = change(ChangeKind::Discovered);
        invalid.key.sender_name.clear();
        assert!(encode_peer_event("s", "e", &invalid).is_err());
        assert!(encode_peer_event("bad id", "e", &change(ChangeKind::Stale)).is_err());
    }
}
