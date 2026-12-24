//! Single-owner, bounded users snapshot source and per-session stream.
use lanlink_core::ipc::ErrorCode;
use lanlink_core::ipc::users_snapshot::{encode_complete, encode_page};
use lanlink_core::peer_snapshot::{PeerSnapshot, SnapshotSequence};
use lanlink_core::peer_table::PeerTable;
use std::io;
use std::rc::{Rc, Weak};

#[derive(Default)]
pub struct SnapshotOwner {
    // None is disabled, not an enabled empty view. Network integration later
    // supplies the sole owner table; no production fixture or socket here.
    table: Option<PeerTable>,
    sequence: SnapshotSequence,
    active: Weak<()>,
}

impl SnapshotOwner {
    pub fn begin(&mut self, request_id: String) -> Result<Option<SnapshotStream>, ErrorCode> {
        let Some(table) = &self.table else {
            return Ok(None);
        };
        if self.active.upgrade().is_some() {
            return Err(ErrorCode::ResourceLimit);
        }
        let snapshot = self
            .sequence
            .capture(table)
            .map_err(|_| ErrorCode::Internal)?;
        let lease = Rc::new(());
        self.active = Rc::downgrade(&lease);
        Ok(Some(SnapshotStream {
            snapshot,
            request_id,
            offset: Some(0),
            _lease: lease,
        }))
    }

    #[cfg(test)]
    pub fn install(&mut self, table: PeerTable) {
        self.table = Some(table);
    }

    #[cfg(test)]
    pub fn active(&self) -> bool {
        self.active.upgrade().is_some()
    }
}

pub struct SnapshotStream {
    snapshot: PeerSnapshot,
    request_id: String,
    offset: Option<usize>,
    // Dropping the session releases both the frozen view and its sole lease,
    // including on errors, shutdown and Windows final drain.
    _lease: Rc<()>,
}

impl SnapshotStream {
    pub fn next_frame(&mut self) -> io::Result<(Vec<u8>, bool)> {
        if let Some(offset) = self.offset {
            let page = self
                .snapshot
                .page(offset)
                .map_err(|_| io::Error::other("invalid snapshot page"))?;
            self.offset = page.next_offset();
            Ok((encode_page(&self.request_id, &page)?, false))
        } else {
            Ok((
                encode_complete(&self.request_id, self.snapshot.id(), self.snapshot.total())?,
                true,
            ))
        }
    }
}

#[cfg(test)]
pub fn fixture_table(count: usize) -> PeerTable {
    use lanlink_core::peer_table::{MAX_PEERS, PeerPolicy};
    use std::net::{Ipv4Addr, SocketAddrV4};
    use std::time::Duration;

    assert!(count <= MAX_PEERS);
    let mut table = PeerTable::new(PeerPolicy {
        capacity: MAX_PEERS,
        ..PeerPolicy::default()
    })
    .unwrap();
    let packet = format!("1:1:{}:{}:1:", "n".repeat(255), "h".repeat(255));
    for i in 0..count {
        let endpoint = SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), (i + 1) as u16);
        table
            .observe(Duration::ZERO, 1, endpoint, packet.as_bytes())
            .unwrap();
    }
    table
}
