//! Bounded, correlated users snapshot wire frames. No transport or discovery
//! socket is opened by this module. A page alone is never a successful query.
use super::users::{self, UsersOutcome};
use super::{ErrorCode, ProtocolError, ResponseIn, VERSION, encode, identifier, object, version};
use crate::ipmsg_discovery::MAX_NAME_BYTES;
use crate::peer_snapshot::{
    MAX_PAGE_ROWS, PeerSnapshot, SnapshotCollector, SnapshotPage, SnapshotRow,
};
use crate::peer_table::{MAX_PEERS, Peer, PeerKey, PeerState};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

#[derive(Debug, Eq, PartialEq)]
pub enum UsersFrame {
    Disabled,
    Failure(ErrorCode),
    Page(SnapshotPage),
    Complete { id: u64, total: usize },
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Enabled {
    Enabled,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum PageStage {
    Page,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum CompleteStage {
    Complete,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum WireState {
    Online,
    Stale,
    Offline,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RowWire {
    interface_scope: u32,
    ipv4: String,
    port: u16,
    name_hex: String,
    host_hex: String,
    state: WireState,
    last_packet: u64,
    observed_secs: u64,
    observed_nanos: u32,
    options: u32,
}

impl From<&SnapshotRow> for RowWire {
    fn from(row: &SnapshotRow) -> Self {
        Self {
            interface_scope: row.key.interface_scope,
            ipv4: row.key.endpoint.ip().to_string(),
            port: row.key.endpoint.port(),
            name_hex: row.name_hex(),
            host_hex: row.host_hex(),
            state: match row.peer.state {
                PeerState::Online => WireState::Online,
                PeerState::Stale => WireState::Stale,
                PeerState::Offline => WireState::Offline,
            },
            last_packet: row.peer.last_packet,
            observed_secs: row.peer.last_observed.as_secs(),
            observed_nanos: row.peer.last_observed.subsec_nanos(),
            options: row.peer.options,
        }
    }
}

fn digit(byte: u8) -> Result<u8, ProtocolError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        _ => Err(ProtocolError::InvalidFrame),
    }
}

pub(super) fn decode_hex(value: &str) -> Result<Vec<u8>, ProtocolError> {
    if value.is_empty() || value.len() > MAX_NAME_BYTES * 2 || !value.len().is_multiple_of(2) {
        return Err(ProtocolError::InvalidFrame);
    }
    value
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| Ok((digit(pair[0])? << 4) | digit(pair[1])?))
        .collect()
}

impl RowWire {
    fn into_row(self) -> Result<SnapshotRow, ProtocolError> {
        let ip: Ipv4Addr = self.ipv4.parse().map_err(|_| ProtocolError::InvalidFrame)?;
        if ip.to_string() != self.ipv4 || self.observed_nanos >= 1_000_000_000 {
            return Err(ProtocolError::InvalidFrame);
        }
        Ok(SnapshotRow {
            key: PeerKey {
                interface_scope: self.interface_scope,
                endpoint: SocketAddrV4::new(ip, self.port),
                sender_name: decode_hex(&self.name_hex)?,
                sender_host: decode_hex(&self.host_hex)?,
            },
            peer: Peer {
                state: match self.state {
                    WireState::Online => PeerState::Online,
                    WireState::Stale => PeerState::Stale,
                    WireState::Offline => PeerState::Offline,
                },
                last_packet: self.last_packet,
                last_observed: Duration::new(self.observed_secs, self.observed_nanos),
                options: self.options,
            },
        })
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PageBody<R> {
    discovery: Enabled,
    stage: PageStage,
    snapshot_id: u64,
    total: usize,
    offset: usize,
    peers: Vec<R>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CompleteBody {
    discovery: Enabled,
    stage: CompleteStage,
    snapshot_id: u64,
    total: usize,
}

#[derive(Serialize)]
struct Success<'a, T> {
    v: u64,
    kind: &'static str,
    request_id: &'a str,
    ok: bool,
    result: T,
}

fn success<T: Serialize>(request_id: &str, result: T) -> Result<Vec<u8>, ProtocolError> {
    if !identifier(request_id) {
        return Err(ProtocolError::InvalidFrame);
    }
    encode(&Success {
        v: VERSION,
        kind: "response",
        request_id,
        ok: true,
        result,
    })
}

pub fn encode_page(request_id: &str, page: &SnapshotPage) -> Result<Vec<u8>, ProtocolError> {
    success(
        request_id,
        PageBody {
            discovery: Enabled::Enabled,
            stage: PageStage::Page,
            snapshot_id: page.id(),
            total: page.total(),
            offset: page.offset(),
            peers: page.rows().iter().map(RowWire::from).collect(),
        },
    )
}

pub fn encode_complete(request_id: &str, id: u64, total: usize) -> Result<Vec<u8>, ProtocolError> {
    if id == 0 || total > MAX_PEERS {
        return Err(ProtocolError::InvalidFrame);
    }
    success(
        request_id,
        CompleteBody {
            discovery: Enabled::Enabled,
            stage: CompleteStage::Complete,
            snapshot_id: id,
            total,
        },
    )
}

pub fn decode_frame(
    payload: &[u8],
    expected_request_id: &str,
) -> Result<UsersFrame, ProtocolError> {
    let response: ResponseIn = object(payload)?;
    version(response.v)?;
    if response.kind != "response"
        || !identifier(&response.request_id)
        || response.request_id != expected_request_id
    {
        return Err(ProtocolError::InvalidFrame);
    }
    if let (true, Some(result), None) = (response.ok, &response.result, &response.error) {
        let bytes = result.get().as_bytes();
        if let Ok(body) = object::<PageBody<Box<RawValue>>>(bytes) {
            if body.peers.len() > MAX_PAGE_ROWS {
                return Err(ProtocolError::InvalidFrame);
            }
            let rows = body
                .peers
                .iter()
                .map(|raw| object::<RowWire>(raw.get().as_bytes())?.into_row())
                .collect::<Result<Vec<_>, _>>()?;
            let page = SnapshotPage::new(body.snapshot_id, body.total, body.offset, rows)
                .map_err(|_| ProtocolError::InvalidFrame)?;
            return Ok(UsersFrame::Page(page));
        }
        if let Ok(body) = object::<CompleteBody>(bytes) {
            if body.snapshot_id == 0 || body.total > MAX_PEERS {
                return Err(ProtocolError::InvalidFrame);
            }
            return Ok(UsersFrame::Complete {
                id: body.snapshot_id,
                total: body.total,
            });
        }
    }
    // The established disabled result and failure schema are unchanged.
    match users::decode_response(payload, expected_request_id)? {
        UsersOutcome::Disabled => Ok(UsersFrame::Disabled),
        UsersOutcome::Failure(code) => Ok(UsersFrame::Failure(code)),
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum UsersRead {
    Pending,
    Disabled,
    Snapshot(PeerSnapshot),
    Failure(ErrorCode),
}

/// One logical query, correlated to one request ID. The caller discards the
/// reader on I/O failure or deadline; no partial rows are exposed.
pub struct UsersReader {
    request_id: String,
    collector: Option<SnapshotCollector>,
    terminal: bool,
}

impl UsersReader {
    pub fn new(request_id: &str) -> Result<Self, ProtocolError> {
        if !identifier(request_id) {
            return Err(ProtocolError::InvalidFrame);
        }
        Ok(Self {
            request_id: request_id.into(),
            collector: None,
            terminal: false,
        })
    }

    pub fn push(&mut self, payload: &[u8]) -> Result<UsersRead, ProtocolError> {
        if self.terminal {
            return Err(ProtocolError::InvalidFrame);
        }
        let result = self.consume(payload);
        if !matches!(result, Ok(UsersRead::Pending)) {
            self.terminal = true;
            self.collector = None;
        }
        result
    }

    fn consume(&mut self, payload: &[u8]) -> Result<UsersRead, ProtocolError> {
        match decode_frame(payload, &self.request_id)? {
            UsersFrame::Page(page) => {
                self.collector
                    .get_or_insert_with(SnapshotCollector::default)
                    .push(page)
                    .map_err(|_| ProtocolError::InvalidFrame)?;
                Ok(UsersRead::Pending)
            }
            UsersFrame::Complete { id, total } => {
                let snapshot = self
                    .collector
                    .take()
                    .ok_or(ProtocolError::InvalidFrame)?
                    .finish()
                    .map_err(|_| ProtocolError::InvalidFrame)?;
                if snapshot.id() != id || snapshot.total() != total {
                    return Err(ProtocolError::InvalidFrame);
                }
                Ok(UsersRead::Snapshot(snapshot))
            }
            UsersFrame::Disabled => {
                if self.collector.is_some() {
                    return Err(ProtocolError::InvalidFrame);
                }
                Ok(UsersRead::Disabled)
            }
            UsersFrame::Failure(code) => Ok(UsersRead::Failure(code)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::MAX_FRAME;

    fn rows(start: u8, count: u8) -> Vec<SnapshotRow> {
        (start..start + count)
            .map(|i| SnapshotRow {
                key: PeerKey {
                    interface_scope: u32::MAX,
                    endpoint: SocketAddrV4::new(Ipv4Addr::new(223, 255, 255, i), u16::MAX),
                    sender_name: vec![0xff; MAX_NAME_BYTES],
                    sender_host: vec![0xfe; MAX_NAME_BYTES],
                },
                peer: Peer {
                    state: PeerState::Offline,
                    last_packet: u64::MAX,
                    last_observed: Duration::new(u64::MAX, 999_999_999),
                    options: !0xff,
                },
            })
            .collect()
    }

    #[test]
    fn largest_page_round_trips_under_frame_bound() {
        let page = SnapshotPage::new(u64::MAX, MAX_PEERS, MAX_PEERS - 32, rows(200, 32)).unwrap();
        let request = "r".repeat(64);
        let payload = encode_page(&request, &page).unwrap();
        assert!(payload.len() <= MAX_FRAME);
        assert_eq!(decode_frame(&payload, &request), Ok(UsersFrame::Page(page)));
        assert_eq!(
            decode_frame(&payload, "other"),
            Err(ProtocolError::InvalidFrame)
        );
    }

    #[test]
    fn whole_snapshot_requires_matching_completion_even_when_empty() {
        for total in [0, 33] {
            let first = SnapshotPage::new(9, total, 0, rows(1, total.min(32) as u8)).unwrap();
            let mut reader = UsersReader::new("r").unwrap();
            assert_eq!(
                reader.push(&encode_page("r", &first).unwrap()),
                Ok(UsersRead::Pending)
            );
            if total > 32 {
                let last = SnapshotPage::new(9, total, 32, rows(33, 1)).unwrap();
                assert_eq!(
                    reader.push(&encode_page("r", &last).unwrap()),
                    Ok(UsersRead::Pending)
                );
            }
            let end = encode_complete("r", 9, total).unwrap();
            let Ok(UsersRead::Snapshot(result)) = reader.push(&end) else {
                panic!("expected complete snapshot");
            };
            assert_eq!(result.total(), total);
            assert_eq!(result.id(), 9);
            assert_eq!(reader.push(&end), Err(ProtocolError::InvalidFrame));
        }
    }

    #[test]
    fn rejects_missing_mixed_or_incorrect_completion() {
        let first = SnapshotPage::new(9, 33, 0, rows(1, 32)).unwrap();
        let last = SnapshotPage::new(9, 33, 32, rows(33, 1)).unwrap();
        let mut reader = UsersReader::new("r").unwrap();
        let end = encode_complete("r", 9, 33).unwrap();
        assert_eq!(reader.push(&end), Err(ProtocolError::InvalidFrame));
        for bad in [
            end.clone(),
            encode_page("r", &first).unwrap(),
            encode_page("r", &SnapshotPage::new(10, 33, 32, rows(33, 1)).unwrap()).unwrap(),
            users::encode_response("r", UsersOutcome::Disabled).unwrap(),
        ] {
            let mut reader = UsersReader::new("r").unwrap();
            assert_eq!(
                reader.push(&encode_page("r", &first).unwrap()),
                Ok(UsersRead::Pending)
            );
            assert_eq!(reader.push(&bad), Err(ProtocolError::InvalidFrame));
            assert_eq!(
                reader.push(&encode_page("r", &last).unwrap()),
                Err(ProtocolError::InvalidFrame)
            );
        }
        for (id, total) in [(10, 33), (9, 32)] {
            let mut reader = UsersReader::new("r").unwrap();
            reader.push(&encode_page("r", &first).unwrap()).unwrap();
            reader.push(&encode_page("r", &last).unwrap()).unwrap();
            assert_eq!(
                reader.push(&encode_complete("r", id, total).unwrap()),
                Err(ProtocolError::InvalidFrame)
            );
        }
    }

    #[test]
    fn old_disabled_and_failure_schema_preserved_and_failure_discards_pages() {
        let mut reader = UsersReader::new("r").unwrap();
        let disabled = users::encode_response("r", UsersOutcome::Disabled).unwrap();
        assert_eq!(reader.push(&disabled), Ok(UsersRead::Disabled));
        let first = SnapshotPage::new(9, 33, 0, rows(1, 32)).unwrap();
        let mut reader = UsersReader::new("r").unwrap();
        reader.push(&encode_page("r", &first).unwrap()).unwrap();
        let failure =
            users::encode_response("r", UsersOutcome::Failure(ErrorCode::Timeout)).unwrap();
        assert_eq!(
            reader.push(&failure),
            Ok(UsersRead::Failure(ErrorCode::Timeout))
        );
        assert_eq!(
            reader.push(&encode_complete("r", 9, 33).unwrap()),
            Err(ProtocolError::InvalidFrame)
        );
    }

    #[test]
    fn strict_row_and_envelope_validation() {
        let mut row = rows(1, 1);
        row[0].key.sender_name = vec![0xff];
        let page = SnapshotPage::new(9, 1, 0, row).unwrap();
        let payload = String::from_utf8(encode_page("r", &page).unwrap()).unwrap();
        for bad in [
            payload.replace("\"name_hex\":\"ff\"", "\"name_hex\":\"FF\""),
            payload.replace("\"name_hex\":\"ff\"", "\"name_hex\":\"f\""),
            payload.replace("\"name_hex\":\"ff\"", "\"name_hex\":\"00\""),
            payload.replace("\"name_hex\":\"ff\"", "\"name_hex\":\"3a\""),
            payload.replace(
                "\"name_hex\":\"ff\"",
                "\"name_hex\":\"ff\",\"name_hex\":\"ff\"",
            ),
            payload.replace("\"port\":65535", "\"port\":0"),
            payload.replace("\"ipv4\":\"223.255.255.1\"", "\"ipv4\":\"224.0.0.1\""),
            payload.replace(
                "\"observed_nanos\":999999999",
                "\"observed_nanos\":1000000000",
            ),
            payload.replace("\"options\":4294967040", "\"options\":1"),
            payload.replace("\"snapshot_id\":9", "\"snapshot_id\":0"),
            payload.replace("\"total\":1", "\"total\":2"),
            payload.replace("\"offset\":0", "\"offset\":32"),
            payload.replace("\"peers\":[{", "\"peers\":[["),
            payload.replace("\"ok\":true", "\"ok\":true,\"error\":null"),
            payload.replace("\"stage\":\"page\"", "\"stage\":\"complete\""),
        ] {
            assert_eq!(
                decode_frame(bad.as_bytes(), "r"),
                Err(ProtocolError::InvalidFrame)
            );
        }
        assert_eq!(
            decode_frame(payload.replace("\"v\":1", "\"v\":2").as_bytes(), "r"),
            Err(ProtocolError::UnsupportedVersion)
        );
        assert!(encode_complete("r", 0, 0).is_err());
        assert!(encode_complete("r", 1, MAX_PEERS + 1).is_err());
    }
}
