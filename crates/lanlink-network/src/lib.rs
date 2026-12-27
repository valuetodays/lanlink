//! Native IPv4 snapshot, authorization and UDP packet metadata transport.
//! Explicit scoped adapters; no Daemon LAN entry point.
#![deny(unsafe_op_in_unsafe_fn)]

use lanlink_core::discovery_policy::{InterfaceAddress, MAX_SNAPSHOT_ADDRESSES};
use std::io;

pub mod authorization;
pub mod desktop_review;
#[cfg(any(
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "windows", target_arch = "x86_64"),
))]
pub mod discovery_session;
mod preflight;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod linux;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub mod linux_route;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub mod linux_udp;
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
mod windows;
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
pub mod windows_route;
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
pub mod windows_udp;

/// Native identity bytes are opaque, sensitive and not a durable hardware ID.
/// Keep all IPv4 rows (including down and loopback) for local-address filtering.
/// Do not log these values.
#[derive(PartialEq, Eq)]
pub struct AdapterAddress {
    pub interface: InterfaceAddress,
    pub adapter_id: Vec<u8>,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn append(rows: &mut Vec<AdapterAddress>, row: AdapterAddress) -> io::Result<()> {
    if rows.len() >= MAX_SNAPSHOT_ADDRESSES {
        return Err(invalid("too many IPv4 interface addresses"));
    }
    if row.interface.selection.index == 0
        || row.interface.selection.prefix > 32
        || row.adapter_id.is_empty()
    {
        return Err(invalid("invalid native interface metadata"));
    }
    rows.push(row);
    Ok(())
}

/// Enumerate IPv4 interfaces without binding or sending any packets.
/// The result is a point-in-time observation, not permission to send.
pub fn snapshot() -> io::Result<Vec<AdapterAddress>> {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    let mut rows = linux::snapshot()?;
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    let mut rows = windows::snapshot()?;
    #[cfg(not(any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "x86_64")
    )))]
    return Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "unsupported native interface platform",
    ));

    #[cfg(any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "x86_64")
    ))]
    {
        rows.sort_by(|a, b| {
            let x = a.interface.selection;
            let y = b.interface.selection;
            (x.index, x.address, x.prefix, &a.adapter_id).cmp(&(
                y.index,
                y.address,
                y.prefix,
                &b.adapter_id,
            ))
        });
        Ok(rows)
    }
}
