//! Explicitly distinguish disabled discovery from an empty observed network.
use lanlink_core::peer_snapshot::PeerSnapshot;
use lanlink_core::peer_table::PeerState;
use lanlink_ipc::users::QueryResult;
use std::io::{self, Write};

fn state_name(state: PeerState) -> &'static str {
    match state {
        PeerState::Online => "online",
        PeerState::Stale => "stale",
        PeerState::Offline => "offline",
    }
}

/// Only accepts a completed, validated snapshot. JSON strings below are
/// canonical IPv4, lowercase hex or fixed enum literals, never raw names.
fn report_snapshot(snapshot: &PeerSnapshot, json: bool, out: &mut impl Write) -> io::Result<()> {
    if json {
        write!(
            out,
            "{{\"ok\":true,\"discovery\":\"enabled\",\"snapshot_id\":{},\"total\":{},\"peers\":[",
            snapshot.id(),
            snapshot.total()
        )?;
    } else {
        writeln!(
            out,
            "Discovery enabled; {} observations (not authenticated identities).",
            snapshot.total()
        )?;
    }
    for (index, row) in snapshot.rows().iter().enumerate() {
        let key = &row.key;
        let peer = &row.peer;
        let state = state_name(peer.state);
        if json {
            if index != 0 {
                write!(out, ",")?;
            }
            write!(
                out,
                concat!(
                    "{{\"interface_scope\":{},\"ipv4\":\"{}\",\"port\":{},",
                    "\"name_hex\":\"{}\",\"host_hex\":\"{}\",\"state\":\"{}\",",
                    "\"last_packet\":{},\"observed_secs\":{},\"observed_nanos\":{},\"options\":{}}}"
                ),
                key.interface_scope,
                key.endpoint.ip(),
                key.endpoint.port(),
                row.name_hex(),
                row.host_hex(),
                state,
                peer.last_packet,
                peer.last_observed.as_secs(),
                peer.last_observed.subsec_nanos(),
                peer.options
            )?;
        } else {
            writeln!(
                out,
                "scope={} endpoint={} state={} name=\"{}\" host=\"{}\"",
                key.interface_scope,
                key.endpoint,
                state,
                row.display_name(),
                row.display_host()
            )?;
        }
    }
    if json {
        writeln!(out, "]}}")?;
    }
    Ok(())
}

fn report(
    result: Result<QueryResult, lanlink_core::ipc::ErrorCode>,
    json: bool,
    out: &mut impl Write,
    err: &mut impl Write,
) -> io::Result<u8> {
    match result {
        Ok(QueryResult::Disabled) => {
            if json {
                writeln!(
                    out,
                    "{{\"ok\":true,\"discovery\":\"disabled\",\"total\":0,\"peers\":[]}}"
                )?;
            } else {
                writeln!(out, "Discovery disabled; no devices observed.")?;
            }
            out.flush()?;
            Ok(0)
        }
        Ok(QueryResult::Snapshot(snapshot)) => {
            report_snapshot(&snapshot, json, out)?;
            out.flush()?;
            Ok(0)
        }
        Err(error) => {
            let (code, name) = crate::lifecycle::error_details(error);
            if json {
                writeln!(err, "{{\"ok\":false,\"error\":\"{name}\"}}")?;
            } else {
                writeln!(err, "Error: {name}")?;
            }
            err.flush()?;
            Ok(code)
        }
    }
}

pub fn run(json: bool, out: &mut impl Write, err: &mut impl Write) -> io::Result<u8> {
    let request_id = format!("cli-{}-users", std::process::id());
    report(lanlink_ipc::users::query(&request_id), json, out, err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lanlink_core::ipc::ErrorCode;
    use lanlink_core::peer_snapshot::SnapshotSequence;
    use lanlink_core::peer_table::{PeerPolicy, PeerTable};
    use std::net::{Ipv4Addr, SocketAddrV4};
    use std::time::Duration;

    fn snapshot(with_row: bool) -> PeerSnapshot {
        let mut table = PeerTable::new(PeerPolicy::default()).unwrap();
        if with_row {
            table
                .observe(
                    Duration::ZERO,
                    1,
                    SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 1), 2425),
                    b"1:1:a\\\"\xff:\xe2\x80\xae:1:",
                )
                .unwrap();
        }
        SnapshotSequence::default().capture(&table).unwrap()
    }

    #[test]
    fn disabled_and_not_running_are_distinct() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(
            report(Ok(QueryResult::Disabled), true, &mut out, &mut err).unwrap(),
            0
        );
        assert_eq!(
            out,
            b"{\"ok\":true,\"discovery\":\"disabled\",\"total\":0,\"peers\":[]}\n"
        );
        assert!(err.is_empty());
        out.clear();
        assert_eq!(
            report(Err(ErrorCode::NotRunning), true, &mut out, &mut err).unwrap(),
            3
        );
        assert!(out.is_empty());
        assert_eq!(err, b"{\"ok\":false,\"error\":\"NOT_RUNNING\"}\n");
    }

    #[test]
    fn enabled_empty_is_not_disabled() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(
            report(
                Ok(QueryResult::Snapshot(snapshot(false))),
                true,
                &mut out,
                &mut err
            )
            .unwrap(),
            0
        );
        assert_eq!(
            out,
            b"{\"ok\":true,\"discovery\":\"enabled\",\"snapshot_id\":1,\"total\":0,\"peers\":[]}\n"
        );
        assert!(err.is_empty());
    }

    #[test]
    fn raw_names_are_hex_in_json_and_escaped_in_text() {
        let snapshot = snapshot(true);
        let mut json = Vec::new();
        report_snapshot(&snapshot, true, &mut json).unwrap();
        assert_eq!(
            json,
            concat!(
                "{\"ok\":true,\"discovery\":\"enabled\",\"snapshot_id\":1,\"total\":1,\"peers\":[",
                "{\"interface_scope\":1,\"ipv4\":\"192.0.2.1\",\"port\":2425,",
                "\"name_hex\":\"615c22ff\",\"host_hex\":\"e280ae\",\"state\":\"online\",",
                "\"last_packet\":1,\"observed_secs\":0,\"observed_nanos\":0,\"options\":0}]}\n"
            )
            .as_bytes()
        );
        let mut text = Vec::new();
        report_snapshot(&snapshot, false, &mut text).unwrap();
        assert_eq!(
            text,
            concat!(
                "Discovery enabled; 1 observations (not authenticated identities).\n",
                "scope=1 endpoint=192.0.2.1:2425 state=online name=\"a\\x5c\\x22\\xff\" ",
                "host=\"\\xe2\\x80\\xae\"\n"
            )
            .as_bytes()
        );
    }
}
