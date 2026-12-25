//! Test-only subprocess for the isolated discovery fixture.
//! Never shipped in the LanLink artifact and never run by cargo test.

#[cfg(any(
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "windows", target_arch = "x86_64"),
))]
fn main() -> std::io::Result<()> {
    use lanlink_network::{discovery_session::DiscoverySession, snapshot};
    use std::io::{self, BufRead, Write};
    use std::net::Ipv4Addr;
    use std::time::Instant;

    let invalid = || io::Error::other("isolated fixture required");
    let mut args = std::env::args().skip(1);
    #[cfg(target_os = "linux")]
    let mut text_mode = false;
    #[cfg(target_os = "linux")]
    {
        let expected = args.next().ok_or_else(invalid)?;
        let host = args.next().ok_or_else(invalid)?;
        let current = std::fs::read_link("/proc/self/ns/net")?;
        let mode = args.next();
        if mode.as_deref() == Some("--text") {
            text_mode = true;
        }
        if expected == host
            || current.to_str() != Some(expected.as_str())
            || (mode.is_some() && !text_mode)
            || args.next().is_some()
        {
            return Err(invalid());
        }
    }
    #[cfg(target_os = "windows")]
    if args.next().as_deref() != Some("--private-windows-lab") || args.next().is_some() {
        return Err(invalid());
    }
    let rows = snapshot()?;
    let mut addresses: Vec<_> = rows
        .iter()
        .map(|row| row.interface.selection.address)
        .collect();
    addresses.sort();
    if addresses
        != [
            Ipv4Addr::LOCALHOST,
            Ipv4Addr::new(192, 0, 2, 1),
            Ipv4Addr::new(198, 51, 100, 1),
        ]
    {
        return Err(invalid());
    }
    let selection = rows
        .iter()
        .find(|row| row.interface.selection.address == Ipv4Addr::new(192, 0, 2, 1))
        .ok_or_else(invalid)?
        .interface
        .selection;
    let excluded = rows
        .iter()
        .find(|row| row.interface.selection.address == Ipv4Addr::new(198, 51, 100, 1))
        .ok_or_else(invalid)?
        .interface
        .selection;
    if selection.prefix != 24 || excluded.prefix != 24 || selection.index == excluded.index {
        return Err(invalid());
    }
    #[cfg(target_os = "linux")]
    if text_mode {
        return text_fixture(selection, excluded);
    }
    let start = Instant::now();
    let mut session = DiscoverySession::bind(&[selection], b"fixture", b"host", 100)?;
    let mut out = io::stdout().lock();
    writeln!(out, "READY")?;
    out.flush()?;
    for command in io::stdin().lock().lines() {
        match command?.as_str() {
            "poll" => match session.poll(start.elapsed()) {
                Ok(_) => {
                    let peers = session.peers().ok_or_else(invalid)?.peers();
                    let good = peers
                        .keys()
                        .filter(|key| key.sender_name == b"allowed")
                        .count();
                    writeln!(out, "PEERS {} {}", peers.len(), good)?;
                }
                Err(_) if session.peers().is_none() => writeln!(out, "REVOKED")?,
                Err(error) => return Err(error),
            },
            "stop" => {
                session.stop(start.elapsed())?;
                if session.peers().is_some() {
                    return Err(invalid());
                }
                writeln!(out, "STOPPED")?;
            }
            "abort" => {
                session.abort();
                writeln!(out, "ABORTED")?;
            }
            "quit" => break,
            _ => return Err(invalid()),
        }
        out.flush()?;
    }
    Ok(())
}

#[cfg(not(any(
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "windows", target_arch = "x86_64"),
)))]
fn main() {
    eprintln!("unsupported isolated fixture platform");
    std::process::exit(1);
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn text_fixture(
    selection: lanlink_core::discovery_policy::InterfaceSelection,
    excluded: lanlink_core::discovery_policy::InterfaceSelection,
) -> std::io::Result<()> {
    use lanlink_core::discovery_policy::{DISCOVERY_PORT, DiscoveryAction};
    use lanlink_core::ipmsg_discovery::DiscoveryMode;
    use lanlink_network::linux_udp::LinuxScopedUdp;
    use std::io::{self, BufRead, Write};
    use std::net::{Ipv4Addr, SocketAddrV4};
    use std::time::{Duration, Instant};

    let fail = || io::Error::other("isolated text fixture failed");
    let destination = SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 2), DISCOVERY_PORT);
    let local = SocketAddrV4::new(selection.address, DISCOVERY_PORT);
    let mut socket = LinuxScopedUdp::bind(selection)?;
    if LinuxScopedUdp::bind(selection).is_ok() {
        return Err(fail());
    }
    let mut out = io::stdout().lock();
    writeln!(out, "READY")?;
    out.flush()?;
    for command in io::stdin().lock().lines() {
        match command?.as_str() {
            "send" => {
                let message = b"1:101:fixture:host:288:synthetic\0";
                let ack = b"1:102:fixture:host:33:201\0";
                for bad in [
                    SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 255), DISCOVERY_PORT),
                    SocketAddrV4::new(Ipv4Addr::new(198, 51, 100, 2), DISCOVERY_PORT),
                    SocketAddrV4::new(*destination.ip(), 0),
                    local,
                ] {
                    if socket.send_text(selection, bad, message).is_ok() {
                        return Err(fail());
                    }
                }
                if socket.send_text(excluded, destination, message).is_ok()
                    || socket
                        .send_text(selection, destination, b"1:1:fixture:host:1:x")
                        .is_ok()
                    || socket
                        .send_text(selection, destination, b"1:1:fixture:host:32:unterminated")
                        .is_ok()
                    || socket
                        .send(
                            DiscoveryAction {
                                interface: selection,
                                destination,
                                mode: DiscoveryMode::AnswerEntry,
                            },
                            message,
                        )
                        .is_ok()
                    || socket.is_revoked()
                {
                    return Err(fail());
                }
                socket.preflight_text(selection, destination)?;
                socket.send_text(selection, destination, message)?;
                socket.send_text(selection, destination, ack)?;
                writeln!(out, "SENT")?;
            }
            "receive" => {
                for expected in [
                    b"1:201:allowed:host:288:synthetic\0".as_slice(),
                    b"1:202:allowed:host:33:101\0",
                ] {
                    let start = Instant::now();
                    loop {
                        if let Some(packet) = socket.try_receive()? {
                            if packet.ingress.source != destination
                                || packet.ingress.destination != local
                                || packet.ingress.interface_index != selection.index
                                || packet.bytes != expected
                            {
                                return Err(fail());
                            }
                            break;
                        }
                        if start.elapsed() >= Duration::from_secs(3) {
                            return Err(fail());
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
                writeln!(out, "RECEIVED")?;
            }
            "reject" => {
                let start = Instant::now();
                let mut oversized = 0;
                while start.elapsed() < Duration::from_millis(500) {
                    match socket.try_receive() {
                        Ok(None) => {}
                        Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                            oversized += 1;
                        }
                        _ => return Err(fail()),
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                if oversized != 1 || socket.is_revoked() {
                    return Err(fail());
                }
                writeln!(out, "REJECTED")?;
            }
            "route-failure" => {
                if socket.preflight_text(selection, destination).is_ok() || !socket.is_revoked() {
                    return Err(fail());
                }
                writeln!(out, "REVOKED")?;
            }
            "revoked" => {
                if socket
                    .send_text(selection, destination, b"1:101:fixture:host:32:synthetic\0")
                    .is_ok()
                    || socket.try_receive().is_ok()
                    || !socket.is_revoked()
                {
                    return Err(fail());
                }
                let _replacement = LinuxScopedUdp::bind(selection)?;
                writeln!(out, "REVOKED")?;
            }
            _ => return Err(fail()),
        }
        out.flush()?;
    }
    Ok(())
}
