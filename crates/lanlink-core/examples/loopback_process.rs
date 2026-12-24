//! Test-only peer for the P02.06B multi-process IPv4 loopback regression.
//! Never used by the product or included in the distribution artifact.

use lanlink_core::ipmsg_discovery::DiscoveryEnvelope;
use lanlink_core::udp_transport::{ReceiveOutcome, UdpTransport};
use std::io::{self, BufRead, Write};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

fn local(port: u16) -> SocketAddrV4 {
    SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)
}

fn receive(transport: &mut UdpTransport) -> io::Result<()> {
    match transport.receive(Duration::from_secs(1), &AtomicBool::new(false))? {
        ReceiveOutcome::Datagram(datagram) => {
            let source = datagram.source.port();
            match DiscoveryEnvelope::parse(&datagram.bytes) {
                Ok(envelope)
                    if envelope.sender_name == b"fixture"
                        && envelope.sender_host == b"host"
                        && envelope.extension == b"probe:\0\xff" =>
                {
                    println!(
                        "DATA {source} {} {}",
                        envelope.packet_number, envelope.command
                    );
                }
                _ => println!("INVALID {source}"),
            }
        }
        ReceiveOutcome::Oversized { source, bytes } => {
            println!("OVERSIZED {} {bytes}", source.port());
        }
        ReceiveOutcome::Timeout => println!("TIMEOUT"),
        ReceiveOutcome::Cancelled => return Err(io::Error::other("unexpected cancellation")),
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::args().nth(1).ok_or("port required")?.parse()?;
    let mut transport = match UdpTransport::bind(local(port)) {
        Ok(socket) => socket,
        Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
            println!("ADDR_IN_USE");
            io::stdout().flush()?;
            std::process::exit(3);
        }
        Err(error) => return Err(error.into()),
    };
    println!("READY {}", transport.local_addr().port());
    io::stdout().flush()?;
    for line in io::stdin().lock().lines() {
        let line = line?;
        let parts: Vec<&str> = line.split_whitespace().collect();
        match parts.as_slice() {
            ["send", port, packet, command] => {
                let envelope = DiscoveryEnvelope {
                    packet_number: packet.parse()?,
                    sender_name: b"fixture",
                    sender_host: b"host",
                    command: command.parse()?,
                    extension: b"probe:\0\xff",
                };
                let bytes = envelope
                    .encode()
                    .map_err(|error| io::Error::other(format!("{error:?}")))?;
                transport.send_to(&bytes, local(port.parse()?))?;
                println!("SENT");
            }
            ["receive"] => receive(&mut transport)?,
            ["stop"] => {
                println!("STOPPED");
                io::stdout().flush()?;
                break;
            }
            _ => return Err("invalid fixture command".into()),
        }
        io::stdout().flush()?;
    }
    Ok(())
}
