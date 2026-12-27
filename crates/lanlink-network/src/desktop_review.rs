//! Desktop discovery v1. Sensitive comparison bytes for a private pipe only.
//! Never decode them into a network scope or use them as a durable identity.
use crate::AdapterAddress;
use std::io::{self, Read, Write};

const LIMIT: usize = 256 * 1024;
pub const MAX_ALIAS_BYTES: usize = 64;
pub const MODE: &str = "--desktop-discovery-v1";

pub fn valid_alias(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_ALIAS_BYTES
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid desktop review")
}

/// The native snapshot and authorization baseline are both ordered by
/// interface index, address, prefix and opaque adapter ID.
pub fn encode(rows: &[AdapterAddress]) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    for row in rows {
        let id = &row.adapter_id;
        if id.is_empty() || id.len() > LIMIT || bytes.len() + 15 + id.len() > LIMIT {
            return Err(invalid());
        }
        let address = row.interface.selection;
        bytes.extend(address.index.to_be_bytes());
        bytes.extend(address.address.octets());
        bytes.push(address.prefix);
        bytes.push(u8::from(row.interface.up));
        bytes.push(u8::from(row.interface.broadcast_capable));
        bytes.extend((id.len() as u32).to_be_bytes());
        bytes.extend(id);
    }
    if bytes.is_empty() {
        return Err(invalid());
    }
    Ok(bytes)
}

pub fn write_frame(mut pipe: impl Write, bytes: &[u8]) -> io::Result<()> {
    if bytes.is_empty() || bytes.len() > LIMIT {
        return Err(invalid());
    }
    pipe.write_all(&(bytes.len() as u32).to_be_bytes())?;
    pipe.write_all(bytes)?;
    pipe.flush()
}

pub fn read_frame(mut pipe: impl Read) -> io::Result<Vec<u8>> {
    let mut header = [0; 4];
    pipe.read_exact(&mut header)?;
    let size = u32::from_be_bytes(header) as usize;
    if !(1..=LIMIT).contains(&size) {
        return Err(invalid());
    }
    let mut bytes = vec![0; size];
    pipe.read_exact(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_bounds_truncation_and_following_command() {
        let mut raw = Vec::new();
        assert!(write_frame(&mut raw, &[]).is_err());
        assert!(write_frame(&mut raw, &vec![1; LIMIT + 1]).is_err());
        assert!(read_frame(&[255; 4][..]).is_err());
        assert!(read_frame(&[0; 4][..]).is_err());
        write_frame(&mut raw, b"fixture").unwrap();
        assert!(read_frame(&raw[..raw.len() - 1]).is_err());
        raw.push(b'S');
        let mut input = raw.as_slice();
        assert_eq!(read_frame(&mut input).unwrap(), b"fixture");
        assert_eq!(input, b"S");
    }
}
