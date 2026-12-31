//! Local-only projection of the current, complete peer snapshot.
use lanlink_core::peer_snapshot::SnapshotRow;
use lanlink_core::peer_table::PeerState;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Filter {
    #[default]
    All,
    Online,
    Stale,
    Offline,
}

impl Filter {
    pub const ALL: [Self; 4] = [Self::All, Self::Online, Self::Stale, Self::Offline];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All states",
            Self::Online => "Online",
            Self::Stale => "Stale",
            Self::Offline => "Offline",
        }
    }

    fn matches(self, state: PeerState) -> bool {
        matches!(
            (self, state),
            (Self::All, _)
                | (Self::Online, PeerState::Online)
                | (Self::Stale, PeerState::Stale)
                | (Self::Offline, PeerState::Offline)
        )
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Sort {
    #[default]
    State,
    Name,
    Endpoint,
}

impl Sort {
    pub const ALL: [Self; 3] = [Self::State, Self::Name, Self::Endpoint];

    pub fn label(self) -> &'static str {
        match self {
            Self::State => "State",
            Self::Name => "Name",
            Self::Endpoint => "Endpoint",
        }
    }
}

fn rank(state: PeerState) -> u8 {
    match state {
        PeerState::Online => 0,
        PeerState::Stale => 1,
        PeerState::Offline => 2,
    }
}

#[derive(Default)]
pub struct DeviceList {
    pub query: String,
    pub filter: Filter,
    pub sort: Sort,
    indices: Vec<usize>,
}

impl DeviceList {
    pub fn indices(&self) -> &[usize] {
        &self.indices
    }

    pub fn clear_rows(&mut self) {
        self.indices.clear();
    }

    // Both the projection and the hidden chat counts use the same predicate.
    // Own the normalized query so rebuilding can mutate indices independently.
    pub fn matcher(&self) -> impl Fn(&SnapshotRow) -> bool + use<> {
        let query = self.query.trim().to_ascii_lowercase();
        let filter = self.filter;
        move |row| {
            filter.matches(row.peer.state)
                && (query.is_empty()
                    || row.display_name().to_ascii_lowercase().contains(&query)
                    || row.display_host().to_ascii_lowercase().contains(&query)
                    || row.key.endpoint.to_string().contains(&query))
        }
    }

    // Keep only indices into the currently owned snapshot, not copies of peers.
    // Rebuild on a new snapshot or control change, never every repaint.
    pub fn rebuild(&mut self, rows: &[SnapshotRow]) {
        self.clear_rows();
        let matches = self.matcher();
        for (index, row) in rows.iter().enumerate() {
            if matches(row) {
                self.indices.push(index);
            }
        }
        // Ties use canonical snapshot order. Display names are reversible ASCII
        // escapes, not inferred character encodings or authenticated identities.
        match self.sort {
            Sort::State => self.indices.sort_by_cached_key(|&index| {
                let row = &rows[index];
                (
                    rank(row.peer.state),
                    row.display_name().to_ascii_lowercase(),
                    index,
                )
            }),
            Sort::Name => self.indices.sort_by_cached_key(|&index| {
                (rows[index].display_name().to_ascii_lowercase(), index)
            }),
            Sort::Endpoint => self.indices.sort_by_key(|&index| {
                let key = &rows[index].key;
                (key.endpoint, key.interface_scope, index)
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lanlink_core::peer_table::{Peer, PeerKey};
    use std::time::Duration;

    fn row(name: &[u8], host: &[u8], endpoint: &str, state: PeerState) -> SnapshotRow {
        SnapshotRow {
            key: PeerKey {
                interface_scope: 1,
                endpoint: endpoint.parse().unwrap(),
                sender_name: name.to_vec(),
                sender_host: host.to_vec(),
            },
            peer: Peer {
                state,
                last_packet: 1,
                last_observed: Duration::ZERO,
                options: 0,
            },
        }
    }

    fn rows() -> Vec<SnapshotRow> {
        vec![
            row(b"Zoe", b"lab-a", "192.0.2.2:2425", PeerState::Online),
            row(b"alpha", b"lab-b", "192.0.2.10:2425", PeerState::Offline),
            row(b"ALPHA", b"lab-c", "192.0.2.3:2425", PeerState::Stale),
            row(b"demo\xff", b"lab-d", "192.0.2.4:2425", PeerState::Online),
        ]
    }

    #[test]
    fn searches_displayed_fields_without_guessing_encoding() {
        let rows = rows();
        let mut list = DeviceList {
            query: " ALpHa ".to_owned(),
            ..Default::default()
        };
        list.rebuild(&rows);
        assert_eq!(list.indices(), &[2, 1]);
        list.query = "LAB-B".to_owned();
        list.rebuild(&rows);
        assert_eq!(list.indices(), &[1]);
        list.query = "192.0.2.10:2425".to_owned();
        list.rebuild(&rows);
        assert_eq!(list.indices(), &[1]);
        list.query = r"\xFF".to_owned();
        list.rebuild(&rows);
        assert_eq!(list.indices(), &[3]);
    }

    #[test]
    fn state_filter_combines_with_search() {
        let rows = rows();
        let mut list = DeviceList::default();
        for (filter, expected) in [
            (Filter::All, vec![3, 0, 2, 1]),
            (Filter::Online, vec![3, 0]),
            (Filter::Stale, vec![2]),
            (Filter::Offline, vec![1]),
        ] {
            list.filter = filter;
            list.rebuild(&rows);
            assert_eq!(list.indices(), expected.as_slice());
        }
        list.filter = Filter::Online;
        list.query = "alpha".to_owned();
        list.rebuild(&rows);
        assert!(list.indices().is_empty());
    }

    #[test]
    fn sorting_is_deterministic_and_endpoint_is_numeric() {
        let rows = rows();
        let mut list = DeviceList::default();
        list.rebuild(&rows);
        assert_eq!(list.indices(), &[3, 0, 2, 1]);
        list.sort = Sort::Name;
        list.rebuild(&rows);
        assert_eq!(list.indices(), &[1, 2, 3, 0]);
        list.sort = Sort::Endpoint;
        list.rebuild(&rows);
        assert_eq!(list.indices(), &[0, 2, 3, 1]);
    }

    #[test]
    fn new_snapshot_replaces_indices_but_retains_controls() {
        let rows = rows();
        let mut list = DeviceList {
            query: "lab".to_owned(),
            filter: Filter::Online,
            sort: Sort::Endpoint,
            ..Default::default()
        };
        list.rebuild(&rows);
        assert_eq!(list.indices(), &[0, 3]);
        list.clear_rows();
        assert!(list.indices().is_empty());
        list.rebuild(&rows[1..2]);
        assert!(list.indices().is_empty());
        list.rebuild(&rows[3..]);
        assert_eq!(list.indices(), &[0]);
        assert_eq!(list.query, "lab");
        assert_eq!(list.filter, Filter::Online);
        assert_eq!(list.sort, Sort::Endpoint);
    }

    #[test]
    fn empty_and_nonmatching_snapshots_have_no_indices() {
        let mut list = DeviceList::default();
        list.rebuild(&[]);
        assert!(list.indices().is_empty());
        list.query = "not-found".to_owned();
        list.rebuild(&rows());
        assert!(list.indices().is_empty());
    }
}
