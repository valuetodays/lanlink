//! Bounded, authenticated v1 lifecycle service.
use lanlink_core::ipc::{ErrorCode, Outcome, State};
#[cfg(any(windows, test))]
use lanlink_core::ipc;
#[cfg(any(windows, test))]
use std::io;
#[cfg(any(windows, test))]
use std::time::Instant;

pub fn outcome(method: &str) -> Outcome {
    match method {
        "status" => Outcome::Success(State::Running),
        "stop" => Outcome::Success(State::Stopping),
        _ => Outcome::Failure(ErrorCode::UnknownMethod),
    }
}

// One authenticated connection, one request, one absolute frame deadline.
// Only a successfully written stop reply allows the daemon to stop.
#[cfg(any(windows, test))]
pub fn serve(
    mut transfer: impl FnMut(&mut [u8], bool, Instant) -> io::Result<usize>,
) -> io::Result<bool> {
    let deadline = Instant::now() + ipc::FRAME_BUDGET;
    let payload = ipc::read_frame(&mut transfer, deadline)?;
    let request = ipc::decode_request(&payload)?;
    let outcome = outcome(&request.method);
    let response = ipc::encode_response(&request.request_id, outcome)?;
    ipc::write_frame(&mut transfer, &response, deadline)?;

    // DisconnectNamedPipe discards unread buffered bytes. Give the client
    // the remaining budget to consume the response and close; never block
    // on FlushFileBuffers. Additional bytes are not a second request.
    let mut extra = [0; 1];
    if Instant::now() < deadline {
        let _ = transfer(&mut extra, false, deadline);
    }
    Ok(outcome == Outcome::Success(State::Stopping))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATUS: &str =
        r#"{"v":1,"kind":"request","request_id":"r-1","method":"status","params":{}}"#;

    fn exchange(payload: &str, fail_write: bool) -> (io::Result<bool>, Vec<u8>) {
        let mut input = (payload.len() as u32).to_be_bytes().to_vec();
        input.extend_from_slice(payload.as_bytes());
        let mut input = input.into_iter();
        let mut output = Vec::new();
        // Fragment both directions to prove that a read is not a frame.
        let result = serve(|buffer, write, _| {
            if write {
                if fail_write {
                    return Err(io::Error::from(io::ErrorKind::BrokenPipe));
                }
                output.push(buffer[0]);
            } else if let Some(byte) = input.next() {
                buffer[0] = byte;
            } else {
                return Ok(0);
            }
            Ok(1)
        });
        (result, output)
    }

    #[test]
    fn fragmented_frames_and_stop_after_reply() {
        let (result, reply) = exchange(STATUS, false);
        assert!(!result.unwrap());
        assert_eq!(
            &reply[4..],
            br#"{"v":1,"kind":"response","request_id":"r-1","ok":true,"result":{"state":"running"}}"#
        );
        assert_eq!(
            u32::from_be_bytes(reply[..4].try_into().unwrap()) as usize,
            reply.len() - 4
        );
        let stop = STATUS.replace("status", "stop");
        assert!(exchange(&stop, false).0.unwrap());
        assert!(exchange(&stop, true).0.is_err());
        let (result, response) = exchange(&STATUS.replace("status", "other"), false);
        assert!(!result.unwrap());
        assert!(
            std::str::from_utf8(&response[4..])
                .unwrap()
                .contains("UNKNOWN_METHOD")
        );
    }

    #[test]
    fn rejects_bad_lengths_and_truncation() {
        for mut bytes in [vec![0, 0, 0, 0], vec![0, 1, 0, 1], vec![0, 0, 0, 2, b'{']] {
            assert!(
                serve(|buffer, write, _| {
                    assert!(!write);
                    let n = bytes.len().min(buffer.len());
                    buffer[..n].copy_from_slice(&bytes[..n]);
                    bytes.drain(..n);
                    Ok(n)
                })
                .is_err()
            );
        }
    }
}
