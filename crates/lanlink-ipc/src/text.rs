//! One-shot typed text IPC requests; never starts the daemon or retries sends.
use crate::{frame_error, native, protocol_error};
use lanlink_core::ipc::text::{
    TextAvailability, TextCommand, TextOutcome, TextSendRequest, decode_candidate_response,
    decode_send_response, decode_status_response, encode_text_request,
};
use lanlink_core::ipc::{self, ErrorCode, ProtocolError};
use lanlink_core::text_send::MessageId;
use std::io;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

fn exchange<T>(
    payload: &[u8],
    deadline: Instant,
    mut transfer: impl FnMut(&mut [u8], bool, Instant) -> io::Result<usize>,
    decode: impl FnOnce(&[u8]) -> Result<TextOutcome<T>, ProtocolError>,
) -> Result<T, ErrorCode> {
    ipc::write_frame(&mut transfer, payload, deadline).map_err(frame_error)?;
    let response = ipc::read_frame(&mut transfer, deadline).map_err(frame_error)?;
    let outcome = decode(&response).map_err(protocol_error)?;
    if Instant::now() >= deadline {
        return Err(ErrorCode::Timeout);
    }
    match outcome {
        TextOutcome::Success(value) => Ok(value),
        TextOutcome::Failure(code) => Err(code),
    }
}

pub(crate) fn request_with<T>(
    connect: impl FnOnce(Instant) -> Result<native::Connection, ErrorCode>,
    request_id: &str,
    command: TextCommand,
    decode: impl FnOnce(&[u8]) -> Result<TextOutcome<T>, ProtocolError>,
) -> Result<T, ErrorCode> {
    let payload = encode_text_request(request_id, &command).map_err(protocol_error)?;
    let outer = Instant::now() + ipc::CONNECT_BUDGET + ipc::FRAME_BUDGET;
    let mut connection = connect(outer - ipc::FRAME_BUDGET)?;
    let deadline = (Instant::now() + ipc::FRAME_BUDGET).min(outer);
    let stop = AtomicBool::new(false);
    exchange(
        &payload,
        deadline,
        |buffer, write, deadline| {
            native::subscription_transfer(&mut connection, buffer, write, &stop, Some(deadline))
        },
        decode,
    )
}

/// Query the canonical current-user daemon without enabling text.
pub fn status(request_id: &str) -> Result<TextAvailability, ErrorCode> {
    request_with(
        native::subscription_connect,
        request_id,
        TextCommand::Status,
        |payload| decode_status_response(payload, request_id),
    )
}

/// Query the owner-selected pending epoch for an explicit first subscription.
/// This never subscribes, enables text, or retries on failure.
pub fn candidate(request_id: &str) -> Result<u64, ErrorCode> {
    candidate_with(request_id, native::subscription_connect)
}

pub(crate) fn candidate_with(
    request_id: &str,
    connect: impl FnOnce(Instant) -> Result<native::Connection, ErrorCode>,
) -> Result<u64, ErrorCode> {
    request_with(connect, request_id, TextCommand::Candidate, |payload| {
        decode_candidate_response(payload, request_id)
    })
}

/// Success is local acceptance only, not submission or delivery.
/// An error after writing may leave the outcome unknown; never retry implicitly.
pub fn send(request_id: &str, send: TextSendRequest) -> Result<MessageId, ErrorCode> {
    let session = send.session;
    request_with(
        native::subscription_connect,
        request_id,
        TextCommand::Send(send),
        |payload| decode_send_response(payload, request_id, session),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use lanlink_core::ipc::text::{
        decode_text_request, encode_send_response, encode_status_response,
    };
    use lanlink_core::ipmsg_text::TextEncoding;
    use lanlink_core::peer_table::PeerKey;
    use std::net::{Ipv4Addr, SocketAddrV4};

    fn frame(payload: &[u8]) -> Vec<u8> {
        let mut wire = (payload.len() as u32).to_be_bytes().to_vec();
        wire.extend_from_slice(payload);
        wire
    }

    fn fragmented<T>(
        request: &[u8],
        wire: &[u8],
        decode: impl FnOnce(&[u8]) -> Result<TextOutcome<T>, ProtocolError>,
    ) -> Result<T, ErrorCode> {
        let deadline = Instant::now() + ipc::FRAME_BUDGET;
        let mut sent = Vec::new();
        let mut offset = 0;
        let result = exchange(
            request,
            deadline,
            |buffer, write, end| {
                assert_eq!(end, deadline);
                if write {
                    sent.push(buffer[0]);
                    return Ok(1);
                }
                if offset == wire.len() {
                    return Ok(0);
                }
                buffer[0] = wire[offset];
                offset += 1;
                Ok(1)
            },
            decode,
        );
        assert_eq!(sent, frame(request));
        result
    }

    fn send_command() -> TextCommand {
        TextCommand::Send(TextSendRequest {
            session: 7,
            peer: PeerKey {
                interface_scope: 1,
                endpoint: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 2425),
                sender_name: b"peer".to_vec(),
                sender_host: b"host".to_vec(),
            },
            encoding: TextEncoding::Utf8,
            body: "hello".into(),
            request_ack: true,
        })
    }

    #[test]
    fn invalid_request_rejected_before_native_connection() {
        assert_eq!(status(""), Err(ErrorCode::InvalidFrame));
        let TextCommand::Send(mut input) = send_command() else {
            panic!("expected send");
        };
        input.session = 0;
        assert_eq!(send("r", input), Err(ErrorCode::InvalidFrame));
    }

    #[test]
    fn candidate_exchange_preserves_denial_and_never_subscribes() {
        use lanlink_core::ipc::text::encode_candidate_response;
        let request = encode_text_request("r", &TextCommand::Candidate).unwrap();
        let denied = TextOutcome::Failure(ErrorCode::AccessDenied);
        let response = encode_candidate_response("r", denied).unwrap();
        assert_eq!(
            fragmented(&request, &frame(&response), |payload| {
                decode_candidate_response(payload, "r")
            }),
            Err(ErrorCode::AccessDenied)
        );
        let response = encode_candidate_response("r", TextOutcome::Success(u64::MAX)).unwrap();
        assert_eq!(
            fragmented(&request, &frame(&response), |payload| {
                decode_candidate_response(payload, "r")
            }),
            Ok(u64::MAX)
        );
    }

    #[test]
    fn text_status_fragmented_all_states() {
        let request = encode_text_request("r", &TextCommand::Status).unwrap();
        for state in [
            TextAvailability::Disabled,
            TextAvailability::Pending,
            TextAvailability::Active(u64::MAX),
            TextAvailability::Closed,
        ] {
            let response = encode_status_response("r", TextOutcome::Success(state)).unwrap();
            assert_eq!(
                fragmented(&request, &frame(&response), |payload| {
                    decode_status_response(payload, "r")
                }),
                Ok(state)
            );
        }
    }

    #[test]
    fn text_send_fragmented_correlated_acceptance() {
        let command = send_command();
        let request = encode_text_request("r", &command).unwrap();
        let decoded = decode_text_request(&request).unwrap();
        assert!(decoded.command == command);
        let id = MessageId {
            session: 7,
            sequence: u64::MAX,
        };
        let response = encode_send_response("r", TextOutcome::Success(id)).unwrap();
        assert_eq!(
            fragmented(&request, &frame(&response), |payload| {
                decode_send_response(payload, "r", 7)
            }),
            Ok(id)
        );
    }

    #[test]
    fn text_send_rejects_wrong_id_epoch_and_propagates_denial() {
        let request = encode_text_request("r", &send_command()).unwrap();
        for (id, session) in [("other", 7), ("r", 8)] {
            let response = encode_send_response(
                id,
                TextOutcome::Success(MessageId {
                    session,
                    sequence: 1,
                }),
            )
            .unwrap();
            assert_eq!(
                fragmented(&request, &frame(&response), |payload| {
                    decode_send_response(payload, "r", 7)
                }),
                Err(ErrorCode::InvalidFrame)
            );
        }
        let response =
            encode_send_response("r", TextOutcome::Failure(ErrorCode::AccessDenied)).unwrap();
        assert_eq!(
            fragmented(&request, &frame(&response), |payload| {
                decode_send_response(payload, "r", 7)
            }),
            Err(ErrorCode::AccessDenied)
        );
    }

    #[test]
    fn text_send_eof_and_bad_frame_are_not_retried() {
        let request = encode_text_request("r", &send_command()).unwrap();
        let response = encode_send_response(
            "r",
            TextOutcome::Success(MessageId {
                session: 7,
                sequence: 1,
            }),
        )
        .unwrap();
        let wire = frame(&response);
        for malformed in [&wire[..0], &wire[..2], &wire[..wire.len() - 1], &[0; 4]] {
            assert_eq!(
                fragmented(&request, malformed, |payload| {
                    decode_send_response(payload, "r", 7)
                }),
                Err(ErrorCode::InvalidFrame)
            );
        }
    }

    #[test]
    fn text_send_timeout_no_retry_or_decode() {
        let request = encode_text_request("r", &send_command()).unwrap();
        let deadline = Instant::now() + ipc::FRAME_BUDGET;
        let mut calls = 0;
        let result = exchange::<MessageId>(
            &request,
            deadline,
            |buffer, write, end| {
                assert_eq!(end, deadline);
                assert!(write);
                calls += 1;
                if calls == 1 {
                    assert!(!buffer.is_empty());
                    return Ok(1);
                }
                Err(io::ErrorKind::TimedOut.into())
            },
            |_| panic!("partial write cannot decode"),
        );
        assert_eq!(result, Err(ErrorCode::Timeout));
        assert_eq!(calls, 2);
        assert_eq!(
            exchange::<MessageId>(
                &request,
                Instant::now(),
                |_, _, _| panic!("expired exchange cannot transfer"),
                |_| panic!("expired exchange cannot decode"),
            ),
            Err(ErrorCode::Timeout)
        );
    }
}
