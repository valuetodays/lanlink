//! One read-only users query on the existing authenticated native transport.
use crate::{frame_error, native, protocol_error};
use lanlink_core::ipc::users_snapshot::{UsersRead, UsersReader};
use lanlink_core::ipc::{self, ErrorCode};
use lanlink_core::peer_snapshot::PeerSnapshot;
use std::io;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

/// Candidate total exchange budget for 128 pages plus completion. Each frame
/// retains the five-second budget; progress never extends the total deadline.
pub const QUERY_BUDGET: Duration = Duration::from_secs(20);

#[derive(Debug, Eq, PartialEq)]
pub enum QueryResult {
    Disabled,
    Snapshot(PeerSnapshot),
}

fn exchange(
    request_id: &str,
    payload: &[u8],
    deadline: Instant,
    mut transfer: impl FnMut(&mut [u8], bool, Instant) -> io::Result<usize>,
) -> Result<QueryResult, ErrorCode> {
    let mut reader = UsersReader::new(request_id).map_err(protocol_error)?;
    let mut frame_deadline = (Instant::now() + ipc::FRAME_BUDGET).min(deadline);
    ipc::write_frame(&mut transfer, payload, frame_deadline).map_err(frame_error)?;
    loop {
        let response = ipc::read_frame(&mut transfer, frame_deadline).map_err(frame_error)?;
        let result = reader.push(&response).map_err(protocol_error)?;
        if Instant::now() >= frame_deadline {
            return Err(ErrorCode::Timeout);
        }
        match result {
            UsersRead::Disabled => return Ok(QueryResult::Disabled),
            UsersRead::Snapshot(snapshot) => return Ok(QueryResult::Snapshot(snapshot)),
            UsersRead::Failure(code) => return Err(code),
            UsersRead::Pending => {
                frame_deadline = (Instant::now() + ipc::FRAME_BUDGET).min(deadline);
            }
        }
    }
}

/// No implicit daemon start, network setup, retry or partial result.
pub fn query(request_id: &str) -> Result<QueryResult, ErrorCode> {
    query_with_connect(request_id, native::subscription_connect)
}

pub(crate) fn query_with_connect(
    request_id: &str,
    connect: impl FnOnce(Instant) -> Result<native::Connection, ErrorCode>,
) -> Result<QueryResult, ErrorCode> {
    let payload = ipc::encode_request(request_id, "users").map_err(protocol_error)?;
    let outer = Instant::now() + ipc::CONNECT_BUDGET + QUERY_BUDGET;
    let connect_deadline = (Instant::now() + ipc::CONNECT_BUDGET).min(outer);
    let mut connection = connect(connect_deadline)?;
    let deadline = (Instant::now() + QUERY_BUDGET).min(outer);
    let stop = AtomicBool::new(false);
    exchange(request_id, &payload, deadline, |buffer, write, deadline| {
        native::subscription_transfer(&mut connection, buffer, write, &stop, Some(deadline))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lanlink_core::ipc::users::{self, UsersOutcome};
    use lanlink_core::ipc::users_snapshot::{encode_complete, encode_page};
    use lanlink_core::peer_snapshot::{MAX_PAGE_ROWS, SnapshotPage, SnapshotRow};
    use lanlink_core::peer_table::{MAX_PEERS, Peer, PeerKey, PeerState};
    use std::net::{Ipv4Addr, SocketAddrV4};

    fn append(wire: &mut Vec<u8>, payload: Vec<u8>) {
        wire.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        wire.extend(payload);
    }

    fn fragmented(
        wire: &[u8],
        deadline: Instant,
        fragment: usize,
    ) -> Result<QueryResult, ErrorCode> {
        let request = ipc::encode_request("r", "users").unwrap();
        let mut used = 0;
        let mut sent = Vec::new();
        let result = exchange("r", &request, deadline, |buffer, write, frame_deadline| {
            assert!(frame_deadline <= deadline);
            let count = buffer.len().min(fragment);
            if write {
                sent.extend_from_slice(&buffer[..count]);
                return Ok(count);
            }
            let count = count.min(wire.len() - used);
            buffer[..count].copy_from_slice(&wire[used..used + count]);
            used += count;
            Ok(count)
        });
        if result.is_ok() {
            assert_eq!(&sent[4..], request.as_slice());
            assert_eq!(used, wire.len());
        }
        result
    }

    fn snapshot_wire(total: usize) -> Vec<u8> {
        let mut wire = Vec::new();
        for offset in (0..total.max(1)).step_by(MAX_PAGE_ROWS) {
            let rows = (offset..(offset + MAX_PAGE_ROWS).min(total))
                .map(|index| SnapshotRow {
                    key: PeerKey {
                        interface_scope: 1,
                        endpoint: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), index as u16 + 1),
                        sender_name: vec![b'a'; 255],
                        sender_host: vec![b'b'; 255],
                    },
                    peer: Peer {
                        state: PeerState::Online,
                        last_packet: 1,
                        last_observed: Duration::ZERO,
                        options: 0,
                    },
                })
                .collect();
            let page = SnapshotPage::new(1, total, offset, rows).unwrap();
            append(&mut wire, encode_page("r", &page).unwrap());
        }
        wire
    }

    #[test]
    fn fragmented_query_uses_correlated_typed_reply() {
        for (id, outcome, expected) in [
            ("r", UsersOutcome::Disabled, Ok(QueryResult::Disabled)),
            (
                "r",
                UsersOutcome::Failure(ErrorCode::AccessDenied),
                Err(ErrorCode::AccessDenied),
            ),
            (
                "other",
                UsersOutcome::Disabled,
                Err(ErrorCode::InvalidFrame),
            ),
        ] {
            let mut wire = Vec::new();
            append(&mut wire, users::encode_response(id, outcome).unwrap());
            assert_eq!(
                fragmented(&wire, Instant::now() + ipc::FRAME_BUDGET, 1),
                expected
            );
        }
    }

    #[test]
    fn full_and_empty_snapshot_requires_completion() {
        for total in [0, 33, MAX_PEERS] {
            let mut wire = snapshot_wire(total);
            assert_eq!(
                fragmented(&wire, Instant::now() + QUERY_BUDGET, 257),
                Err(ErrorCode::InvalidFrame)
            );
            append(&mut wire, encode_complete("r", 1, total).unwrap());
            let QueryResult::Snapshot(snapshot) =
                fragmented(&wire, Instant::now() + QUERY_BUDGET, 257).unwrap()
            else {
                panic!("expected snapshot");
            };
            assert_eq!(snapshot.total(), total);
            assert_eq!(snapshot.id(), 1);
            for (index, row) in snapshot.rows().iter().enumerate() {
                assert_eq!(row.key.endpoint.port(), index as u16 + 1);
            }
        }
    }

    #[test]
    fn failure_midstream_and_expired_deadline_discard_snapshot() {
        let mut wire = snapshot_wire(33);
        append(
            &mut wire,
            users::encode_response("r", UsersOutcome::Failure(ErrorCode::ResourceLimit)).unwrap(),
        );
        assert_eq!(
            fragmented(&wire, Instant::now() + QUERY_BUDGET, 257),
            Err(ErrorCode::ResourceLimit)
        );
        let request = ipc::encode_request("r", "users").unwrap();
        assert_eq!(
            exchange("r", &request, Instant::now(), |_, _, _| {
                panic!("expired query must not transfer");
            }),
            Err(ErrorCode::Timeout)
        );
    }
}
