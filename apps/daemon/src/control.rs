//! Bounded v1 lifecycle request subset; general JSON support belongs to P01.03.
use std::io;
use std::time::{Duration, Instant};

const MAX_FRAME: usize = 65_536;
const BUDGET: Duration = Duration::from_secs(5);

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid control frame")
}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

// The lifecycle subset accepts only unescaped ASCII identifiers and empty
// params. This is a strict subset of the v1 JSON wire format, not a new protocol.
struct Parser<'a>(&'a str);

impl<'a> Parser<'a> {
    fn trim(&mut self) {
        self.0 = self.0.trim_start_matches([' ', '\t', '\r', '\n']);
    }

    fn take(&mut self, token: &str) -> bool {
        self.trim();
        if let Some(rest) = self.0.strip_prefix(token) {
            self.0 = rest;
            true
        } else {
            false
        }
    }

    fn string(&mut self) -> io::Result<&'a str> {
        if !self.take("\"") {
            return Err(invalid());
        }
        let (value, rest) = self.0.split_once('"').ok_or_else(invalid)?;
        if !identifier(value) {
            return Err(invalid());
        }
        self.0 = rest;
        Ok(value)
    }
}

fn request(payload: &[u8]) -> io::Result<(&str, &str)> {
    let mut p = Parser(std::str::from_utf8(payload).map_err(|_| invalid())?);
    let mut seen = 0;
    let mut id = "";
    let mut method = "";
    if !p.take("{") {
        return Err(invalid());
    }
    loop {
        let key = p.string()?;
        if !p.take(":") {
            return Err(invalid());
        }
        let bit = match key {
            "v" if p.take("1") => 1,
            "kind" if p.string()? == "request" => 2,
            "request_id" => {
                id = p.string()?;
                4
            }
            "method" => {
                method = p.string()?;
                8
            }
            "params" if p.take("{") && p.take("}") => 16,
            _ => return Err(invalid()),
        };
        if seen & bit != 0 {
            return Err(invalid());
        }
        seen |= bit;
        if p.take("}") {
            break;
        }
        if !p.take(",") {
            return Err(invalid());
        }
    }
    p.trim();
    if seen != 31 || !p.0.is_empty() {
        return Err(invalid());
    }
    Ok((id, method))
}

fn exact(
    transfer: &mut impl FnMut(&mut [u8], bool, Instant) -> io::Result<usize>,
    mut buffer: &mut [u8],
    write: bool,
    deadline: Instant,
) -> io::Result<()> {
    while !buffer.is_empty() {
        if Instant::now() >= deadline {
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        let count = transfer(buffer, write, deadline)?;
        if count == 0 || count > buffer.len() {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        buffer = &mut buffer[count..];
    }
    Ok(())
}

// One authenticated connection, one request, one absolute frame deadline.
// Only a successfully written stop reply allows the daemon to stop.
pub fn serve(
    mut transfer: impl FnMut(&mut [u8], bool, Instant) -> io::Result<usize>,
) -> io::Result<bool> {
    let deadline = Instant::now() + BUDGET;
    let mut head = [0; 4];
    exact(&mut transfer, &mut head, false, deadline)?;
    let len = u32::from_be_bytes(head) as usize;
    if len == 0 || len > MAX_FRAME {
        return Err(invalid());
    }
    let mut payload = vec![0; len];
    exact(&mut transfer, &mut payload, false, deadline)?;
    let (id, method) = request(&payload)?;
    let body = match method {
        "status" => r#""ok":true,"result":{"state":"running"}"#,
        "stop" => r#""ok":true,"result":{"state":"stopping"}"#,
        _ => r#""ok":false,"error":{"code":"UNKNOWN_METHOD"}"#,
    };
    let response = format!(r#"{{"v":1,"kind":"response","request_id":"{id}",{body}}}"#);
    let mut frame = (response.len() as u32).to_be_bytes().to_vec();
    frame.extend_from_slice(response.as_bytes());
    exact(&mut transfer, &mut frame, true, deadline)?;

    // DisconnectNamedPipe discards unread buffered bytes. Give the client
    // the remaining budget to consume the response and close; never block
    // on FlushFileBuffers. Additional bytes are not a second request.
    let mut extra = [0; 1];
    if Instant::now() < deadline {
        let _ = transfer(&mut extra, false, deadline);
    }
    Ok(method == "stop")
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATUS: &str =
        r#"{"v":1,"kind":"request","request_id":"r-1","method":"status","params":{}}"#;

    #[test]
    fn strict_lifecycle_shape() {
        assert_eq!(request(STATUS.as_bytes()).unwrap(), ("r-1", "status"));
        let reordered =
            br#" { "params": { }, "method":"stop", "request_id":"a_1", "kind":"request", "v": 1 } "#;
        assert_eq!(request(reordered).unwrap(), ("a_1", "stop"));
        for bad in [
            STATUS.replace("1,", "2,"),
            STATUS.replace("\"v\":1", "\"v\":1,\"v\":1"),
            STATUS.replace("r-1", "bad id"),
            STATUS.replace("\"params\":{}", "\"params\":{\"x\":1}"),
            STATUS.replace("\"request\"", "\"event\""),
            format!("{STATUS}x"),
            STATUS.replace("\"v\":1", "\"v\":1.0"),
        ] {
            assert!(request(bad.as_bytes()).is_err());
        }
        assert!(request(&[255]).is_err());
    }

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
