//! One read-only users query on the existing authenticated native transport.
use crate::{frame_error, native, protocol_error};
use lanlink_core::ipc::users::{self, UsersOutcome};
use lanlink_core::ipc::{self, ErrorCode};
use std::io;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

fn exchange(
    request_id: &str,
    payload: &[u8],
    deadline: Instant,
    mut transfer: impl FnMut(&mut [u8], bool, Instant) -> io::Result<usize>,
) -> Result<(), ErrorCode> {
    ipc::write_frame(&mut transfer, payload, deadline).map_err(frame_error)?;
    let response = ipc::read_frame(&mut transfer, deadline).map_err(frame_error)?;
    match users::decode_response(&response, request_id).map_err(protocol_error)? {
        UsersOutcome::Disabled => Ok(()),
        UsersOutcome::Failure(code) => Err(code),
    }
}

/// The initial contract only reports that discovery is disabled. No implicit
/// daemon start, network setup, or retry follows this query.
pub fn query(request_id: &str) -> Result<(), ErrorCode> {
    let payload = ipc::encode_request(request_id, "users").map_err(protocol_error)?;
    let outer = Instant::now() + ipc::CONNECT_BUDGET + ipc::FRAME_BUDGET;
    let connect_deadline = (Instant::now() + ipc::CONNECT_BUDGET).min(outer);
    let mut connection = native::subscription_connect(connect_deadline)?;
    let deadline = (Instant::now() + ipc::FRAME_BUDGET).min(outer);
    let stop = AtomicBool::new(false);
    exchange(request_id, &payload, deadline, |buffer, write, deadline| {
        native::subscription_transfer(&mut connection, buffer, write, &stop, Some(deadline))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragmented_query_uses_correlated_typed_reply() {
        let request = ipc::encode_request("r", "users").unwrap();
        for (id, outcome, expected) in [
            ("r", UsersOutcome::Disabled, Ok(())),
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
            let response = users::encode_response(id, outcome).unwrap();
            let mut wire = (response.len() as u32).to_be_bytes().to_vec();
            wire.extend(response);
            let mut read = wire.into_iter();
            let mut sent = Vec::new();
            let result = exchange(
                "r",
                &request,
                Instant::now() + ipc::FRAME_BUDGET,
                |buffer, write, _| {
                    if write {
                        sent.push(buffer[0]);
                    } else if let Some(byte) = read.next() {
                        buffer[0] = byte;
                    } else {
                        return Ok(0);
                    }
                    Ok(1)
                },
            );
            assert_eq!(result, expected);
            assert_eq!(&sent[4..], request.as_slice());
        }
    }
}
