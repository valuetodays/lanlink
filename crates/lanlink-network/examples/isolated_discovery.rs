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
    {
        let expected = args.next().ok_or_else(invalid)?;
        let host = args.next().ok_or_else(invalid)?;
        let current = std::fs::read_link("/proc/self/ns/net")?;
        if expected == host || current.to_str() != Some(expected.as_str()) || args.next().is_some()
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
