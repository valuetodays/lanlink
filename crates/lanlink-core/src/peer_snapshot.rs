//! Immutable, bounded local views of unauthenticated discovery observations.
//! No socket, clock advance, IPC session, persistent identity or character-set guess.
use crate::ipmsg_discovery::valid_name;
use crate::peer_table::{MAX_PEERS, Peer, PeerKey, PeerTable, valid_source};

pub const MAX_PAGE_ROWS: usize = 32;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SnapshotRow {
    pub key: PeerKey,
    pub peer: Peer,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnapshotError {
    IdExhausted,
    InvalidPage,
    InconsistentPage,
    Incomplete,
}

pub(crate) fn valid_key(key: &PeerKey) -> bool {
    valid_source(key.endpoint) && valid_name(&key.sender_name) && valid_name(&key.sender_host)
}

fn valid_row(row: &SnapshotRow) -> bool {
    valid_key(&row.key) && row.peer.options & 0xff == 0
}

const HEX: &[u8; 16] = b"0123456789abcdef";

fn append_hex(output: &mut String, byte: u8) {
    output.push(char::from(HEX[usize::from(byte >> 4)]));
    output.push(char::from(HEX[usize::from(byte & 0x0f)]));
}

impl SnapshotRow {
    /// The raw bytes remain the key; ASCII-only hex is suitable for a bounded
    /// future wire representation. Do not guess a legacy code page.
    pub fn name_hex(&self) -> String {
        hex(&self.key.sender_name)
    }

    pub fn host_hex(&self) -> String {
        hex(&self.key.sender_host)
    }

    pub fn display_name(&self) -> String {
        escape_name_bytes(&self.key.sender_name)
    }

    pub fn display_host(&self) -> String {
        escape_name_bytes(&self.key.sender_host)
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    let mut output = String::new();
    for &byte in bytes {
        append_hex(&mut output, byte);
    }
    output
}

/// Reversible ASCII presentation of untrusted peer name or host bytes.
pub fn escape_name_bytes(bytes: &[u8]) -> String {
    let mut output = String::new();
    for &byte in bytes {
        if (b' '..=b'~').contains(&byte) && byte != b'\\' && byte != b'"' {
            output.push(char::from(byte));
        } else {
            output.push_str("\\x");
            append_hex(&mut output, byte);
        }
    }
    output
}

fn expected_count(total: usize, offset: usize) -> Result<usize, SnapshotError> {
    if total > MAX_PEERS
        || (total == 0 && offset != 0)
        || (total != 0 && offset >= total)
        || !offset.is_multiple_of(MAX_PAGE_ROWS)
    {
        return Err(SnapshotError::InvalidPage);
    }
    Ok((total - offset).min(MAX_PAGE_ROWS))
}

/// Owned page with checked shape and strict key ordering. Fields cannot be
/// mutated after construction; future IPC decoders must use this constructor.
#[derive(Debug, Eq, PartialEq)]
pub struct SnapshotPage {
    id: u64,
    total: usize,
    offset: usize,
    rows: Vec<SnapshotRow>,
}

impl SnapshotPage {
    pub fn new(
        id: u64,
        total: usize,
        offset: usize,
        rows: Vec<SnapshotRow>,
    ) -> Result<Self, SnapshotError> {
        let count = expected_count(total, offset)?;
        if id == 0
            || rows.len() != count
            || !rows.iter().all(valid_row)
            || !rows.windows(2).all(|pair| pair[0].key < pair[1].key)
        {
            return Err(SnapshotError::InvalidPage);
        }
        Ok(Self {
            id,
            total,
            offset,
            rows,
        })
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn total(&self) -> usize {
        self.total
    }

    pub fn offset(&self) -> usize {
        self.offset
    }

    pub fn rows(&self) -> &[SnapshotRow] {
        &self.rows
    }

    pub fn next_offset(&self) -> Option<usize> {
        let end = self.offset + self.rows.len();
        (end < self.total).then_some(end)
    }
}

/// One frozen view at a single owner-controlled cut. The ID is query-local
/// provenance, not an authenticated peer identity, nor durable across restart.
#[derive(Debug, Eq, PartialEq)]
pub struct PeerSnapshot {
    id: u64,
    rows: Vec<SnapshotRow>,
}

impl PeerSnapshot {
    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn total(&self) -> usize {
        self.rows.len()
    }

    pub fn rows(&self) -> &[SnapshotRow] {
        &self.rows
    }

    pub fn page(&self, offset: usize) -> Result<SnapshotPage, SnapshotError> {
        let count = expected_count(self.total(), offset)?;
        SnapshotPage::new(
            self.id,
            self.total(),
            offset,
            self.rows[offset..offset + count].to_vec(),
        )
    }
}

/// Exactly one sequence per future daemon owner; the counter never wraps.
/// Capturing clones the bounded table, not a live iterator across awaits.
#[derive(Default)]
pub struct SnapshotSequence {
    last_id: u64,
}

impl SnapshotSequence {
    pub fn capture(&mut self, table: &PeerTable) -> Result<PeerSnapshot, SnapshotError> {
        let id = self
            .last_id
            .checked_add(1)
            .ok_or(SnapshotError::IdExhausted)?;
        let rows = table
            .peers()
            .iter()
            .map(|(key, peer)| SnapshotRow {
                key: key.clone(),
                peer: peer.clone(),
            })
            .collect();
        self.last_id = id;
        Ok(PeerSnapshot { id, rows })
    }
}

/// Assemble exactly one complete snapshot from sequential pages. Failed
/// collection is terminal; a partial view can never be returned as complete.
#[derive(Default)]
pub struct SnapshotCollector {
    id: Option<u64>,
    total: usize,
    rows: Vec<SnapshotRow>,
    failed: bool,
}

impl SnapshotCollector {
    pub fn push(&mut self, page: SnapshotPage) -> Result<(), SnapshotError> {
        if self.failed
            || page.offset != self.rows.len()
            || self.id.is_some_and(|id| {
                id != page.id || self.total != page.total || self.rows.len() == self.total
            })
            || self
                .rows
                .last()
                .zip(page.rows.first())
                .is_some_and(|(last, first)| last.key >= first.key)
        {
            self.failed = true;
            return Err(SnapshotError::InconsistentPage);
        }
        self.id = Some(page.id);
        self.total = page.total;
        self.rows.extend(page.rows);
        Ok(())
    }

    pub fn finish(self) -> Result<PeerSnapshot, SnapshotError> {
        if self.failed {
            return Err(SnapshotError::InconsistentPage);
        }
        if self.rows.len() != self.total {
            return Err(SnapshotError::Incomplete);
        }
        let id = self.id.ok_or(SnapshotError::Incomplete)?;
        Ok(PeerSnapshot {
            id,
            rows: self.rows,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipmsg_discovery::MAX_NAME_BYTES;
    use crate::peer_table::{PeerPolicy, PeerState};
    use std::net::{Ipv4Addr, SocketAddrV4};
    use std::time::Duration;

    fn table(count: u8) -> PeerTable {
        let mut table = PeerTable::new(PeerPolicy::default()).unwrap();
        for i in (1..=count).rev() {
            let endpoint = SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, i), 2425);
            table
                .observe(Duration::ZERO, 1, endpoint, b"1:1:user:host:1:")
                .unwrap();
        }
        table
    }

    #[test]
    fn empty_snapshot_is_not_a_missing_page() {
        let snapshot = SnapshotSequence::default().capture(&table(0)).unwrap();
        let page = snapshot.page(0).unwrap();
        assert_eq!(page.total(), 0);
        assert_eq!(page.offset(), 0);
        assert!(page.rows().is_empty());
        assert_eq!(page.next_offset(), None);
        assert_eq!(snapshot.page(32), Err(SnapshotError::InvalidPage));
        assert_eq!(
            SnapshotCollector::default().finish(),
            Err(SnapshotError::Incomplete)
        );
        let mut collector = SnapshotCollector::default();
        collector.push(page).unwrap();
        assert_eq!(collector.finish().unwrap(), snapshot);
    }

    #[test]
    fn page_boundaries_cover_every_row_once_and_keep_order() {
        for count in [1, 31, 32, 33, 64, 65] {
            let snapshot = SnapshotSequence::default().capture(&table(count)).unwrap();
            let mut offset = 0;
            let mut collector = SnapshotCollector::default();
            loop {
                let page = snapshot.page(offset).unwrap();
                assert_eq!(page.id(), snapshot.id());
                assert_eq!(page.total(), usize::from(count));
                assert!(page.rows().len() <= MAX_PAGE_ROWS);
                let next = page.next_offset();
                collector.push(page).unwrap();
                match next {
                    Some(next) => offset = next,
                    None => break,
                }
            }
            let complete = collector.finish().unwrap();
            assert_eq!(complete, snapshot);
            let ends: Vec<_> = complete
                .rows()
                .iter()
                .map(|row| row.key.endpoint.ip().octets()[3])
                .collect();
            assert_eq!(ends, (1..=count).collect::<Vec<_>>());
            assert_eq!(snapshot.page(1), Err(SnapshotError::InvalidPage));
            assert_eq!(snapshot.page(usize::MAX), Err(SnapshotError::InvalidPage));
        }
    }

    #[test]
    fn frozen_view_does_not_change_with_refresh_exit_or_forget() {
        let mut table = table(33);
        let mut sequence = SnapshotSequence::default();
        let first = sequence.capture(&table).unwrap();
        let first_page = first.page(0).unwrap();
        let endpoint = first.rows()[32].key.endpoint;
        table
            .observe(Duration::from_secs(1), 1, endpoint, b"1:2:user:host:2:")
            .unwrap();
        let second = sequence.capture(&table).unwrap();
        assert_ne!(first.id(), second.id());
        assert_eq!(first.page(0).unwrap(), first_page);
        assert_eq!(
            first.page(32).unwrap().rows()[0].peer.state,
            PeerState::Online
        );
        assert_eq!(
            second.page(32).unwrap().rows()[0].peer.state,
            PeerState::Offline
        );
        table.forget_all();
        assert_eq!(sequence.capture(&table).unwrap().total(), 0);
        assert_eq!(first.total(), 33);
        assert_eq!(second.total(), 33);
    }

    #[test]
    fn fails_closed_on_mixed_skipped_duplicate_or_incomplete_pages() {
        let mut sequence = SnapshotSequence::default();
        let first = sequence.capture(&table(65)).unwrap();
        let second = sequence.capture(&table(65)).unwrap();
        let mut collector = SnapshotCollector::default();
        collector.push(first.page(0).unwrap()).unwrap();
        assert_eq!(collector.finish(), Err(SnapshotError::Incomplete));
        for wrong in [
            second.page(32).unwrap(),
            first.page(64).unwrap(),
            first.page(0).unwrap(),
            SnapshotPage::new(first.id(), 64, 32, first.rows()[32..64].to_vec()).unwrap(),
        ] {
            let mut collector = SnapshotCollector::default();
            collector.push(first.page(0).unwrap()).unwrap();
            assert_eq!(collector.push(wrong), Err(SnapshotError::InconsistentPage));
            assert_eq!(
                collector.push(first.page(32).unwrap()),
                Err(SnapshotError::InconsistentPage)
            );
            assert_eq!(collector.finish(), Err(SnapshotError::InconsistentPage));
        }
        let mut collector = SnapshotCollector::default();
        collector.push(first.page(0).unwrap()).unwrap();
        let overlap =
            SnapshotPage::new(first.id(), first.total(), 32, first.rows()[..32].to_vec()).unwrap();
        assert_eq!(
            collector.push(overlap),
            Err(SnapshotError::InconsistentPage)
        );
        let empty = sequence.capture(&table(0)).unwrap();
        let mut collector = SnapshotCollector::default();
        collector.push(empty.page(0).unwrap()).unwrap();
        assert_eq!(
            collector.push(empty.page(0).unwrap()),
            Err(SnapshotError::InconsistentPage)
        );
    }

    #[test]
    fn rejects_invalid_page_shape_row_and_counter_wrap() {
        let snapshot = SnapshotSequence::default().capture(&table(2)).unwrap();
        let rows = snapshot.rows().to_vec();
        assert_eq!(
            SnapshotPage::new(0, 2, 0, rows.clone()),
            Err(SnapshotError::InvalidPage)
        );
        assert_eq!(
            SnapshotPage::new(1, MAX_PEERS + 1, 0, vec![]),
            Err(SnapshotError::InvalidPage)
        );
        assert_eq!(
            SnapshotPage::new(1, 2, 0, rows[..1].to_vec()),
            Err(SnapshotError::InvalidPage)
        );
        let mut bad_order = rows.clone();
        bad_order.reverse();
        assert_eq!(
            SnapshotPage::new(1, 2, 0, bad_order),
            Err(SnapshotError::InvalidPage)
        );
        for name in [vec![], vec![b'x'; MAX_NAME_BYTES + 1], vec![0], vec![b':']] {
            let mut invalid = rows.clone();
            invalid[0].key.sender_name = name;
            assert_eq!(
                SnapshotPage::new(1, 2, 0, invalid),
                Err(SnapshotError::InvalidPage)
            );
        }
        let mut sequence = SnapshotSequence { last_id: u64::MAX };
        assert_eq!(sequence.capture(&table(1)), Err(SnapshotError::IdExhausted));
    }

    #[test]
    fn maximum_page_names_and_table_count_are_bounded() {
        let snapshot = SnapshotSequence::default().capture(&table(32)).unwrap();
        let mut rows = snapshot.rows().to_vec();
        for row in &mut rows {
            row.key.sender_name = vec![0xff; MAX_NAME_BYTES];
            row.key.sender_host = vec![0xfe; MAX_NAME_BYTES];
        }
        let page = SnapshotPage::new(1, MAX_PEERS, 0, rows).unwrap();
        assert_eq!(page.rows().len(), MAX_PAGE_ROWS);
        assert_eq!(page.next_offset(), Some(MAX_PAGE_ROWS));
        for row in page.rows() {
            assert_eq!(row.name_hex().len(), MAX_NAME_BYTES * 2);
            assert_eq!(row.host_hex().len(), MAX_NAME_BYTES * 2);
            assert_eq!(row.display_name().len(), MAX_NAME_BYTES * 4);
            assert_eq!(row.display_host().len(), MAX_NAME_BYTES * 4);
        }
    }

    #[test]
    fn raw_names_preserved_and_terminal_output_escaped_without_guessing() {
        let mut table = PeerTable::new(PeerPolicy::default()).unwrap();
        table
            .observe(
                Duration::ZERO,
                1,
                SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 2425),
                b"1:1:a\\\"\xff:\xe2\x80\xae:1:",
            )
            .unwrap();
        let snapshot = SnapshotSequence::default().capture(&table).unwrap();
        let row = &snapshot.rows()[0];
        assert_eq!(row.key.sender_name.as_slice(), b"a\\\"\xff");
        assert_eq!(row.name_hex(), "615c22ff");
        assert_eq!(row.display_name(), "a\\x5c\\x22\\xff");
        assert_eq!(row.host_hex(), "e280ae");
        assert_eq!(row.display_host(), "\\xe2\\x80\\xae");
    }
}
