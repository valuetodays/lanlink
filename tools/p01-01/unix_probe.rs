//! Isolated P01.01 native Linux IPC probe (not product code).
use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::time::Duration;

const MAX: usize = 64 * 1024;
fn write_frame(mut out: impl Write, payload: &[u8]) -> io::Result<()> {
    if payload.is_empty() || payload.len() > MAX {
        return Err(io::ErrorKind::InvalidData.into());
    }
    out.write_all(&(payload.len() as u32).to_be_bytes())?;
    out.write_all(payload)
}
fn read_frame(mut input: impl Read) -> io::Result<Vec<u8>> {
    let mut header = [0; 4];
    input.read_exact(&mut header)?;
    let len = u32::from_be_bytes(header) as usize;
    if len == 0 || len > MAX {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; len];
    input.read_exact(&mut body)?;
    Ok(body)
}
fn expect_payload(actual: &[u8], expected: &[u8]) -> io::Result<()> {
    if actual != expected {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}
fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let mode = args.next().ok_or(io::ErrorKind::InvalidInput)?;
    let path = args.next().ok_or(io::ErrorKind::InvalidInput)?;
    let path = Path::new(&path);
    if mode == "serve" {
        let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        if fs::metadata(dir)?.mode() & 0o777 != 0o700 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let listener = UnixListener::bind(path)?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        match UnixListener::bind(path) {
            Err(e) if e.kind() == io::ErrorKind::AddrInUse => {}
            _ => return Err(io::ErrorKind::Other.into()),
        }
        println!("[PASS] exclusive bind");
        let (mut stream, _) = listener.accept()?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        expect_payload(&read_frame(&mut stream)?, b"ping")?;
        write_frame(&mut stream, b"pong")?;
        println!("[PASS] native Unix socket server");
        Ok(())
    } else if mode == "client" {
        let mut stream = UnixStream::connect(path)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        write_frame(&mut stream, b"ping")?;
        expect_payload(&read_frame(&mut stream)?, b"pong")?;
        println!("[PASS] native Unix socket client");
        Ok(())
    } else {
        Err(io::ErrorKind::InvalidInput.into())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_and_bad_inputs() {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, b"ping").unwrap();
        write_frame(&mut bytes, b"pong").unwrap();
        let mut stream = bytes.as_slice();
        assert_eq!(read_frame(&mut stream).unwrap(), b"ping");
        assert_eq!(read_frame(&mut stream).unwrap(), b"pong");
        assert!(read_frame(&[0, 0, 0, 0][..]).is_err());
        assert!(read_frame(&[0, 1, 0, 1][..]).is_err());
        assert!(read_frame(&[0, 0, 0, 4, b'p'][..]).is_err());
        assert!(read_frame(&[0, 0][..]).is_err());
        assert!(write_frame(Vec::new(), &[]).is_err());
        assert!(write_frame(Vec::new(), &vec![0; MAX + 1]).is_err());
    }
}
