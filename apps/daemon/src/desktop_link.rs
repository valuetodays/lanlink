//! Only the desktop-specific foreground form uses these inherited pipes.
use lanlink_network::desktop_review::read_frame;
use std::io::{self, Read};
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

fn requested_stop(mut input: impl Read) -> bool {
    let mut byte = [0];
    input.read_exact(&mut byte).is_ok() && byte == [b'S']
}

pub(super) fn receive() -> io::Result<Vec<u8>> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("desktop-control".to_owned())
        .spawn(move || {
            let mut input = io::stdin().lock();
            if let Ok(bytes) = read_frame(&mut input)
                && tx.send(bytes).is_ok()
                && requested_stop(input)
            {
                super::STOP.store(true, Ordering::Relaxed);
            }
        })?;
    rx.recv_timeout(Duration::from_secs(5))
        .map_err(|_| io::Error::other("desktop review unavailable"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_desktop_does_not_stop_an_independent_daemon() {
        assert!(!requested_stop(&b""[..]));
        assert!(!requested_stop(&b"?"[..]));
        assert!(requested_stop(&b"S"[..]));
    }
}
