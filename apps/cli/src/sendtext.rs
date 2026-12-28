//! A single explicit submission. The daemon owns all network retries.
use crate::subscription::report;
use lanlink_core::ipc::ErrorCode;
use lanlink_core::ipc::text::events::TextEventData;
use lanlink_core::ipc::text::{TextAvailability, TextSendRequest};
use lanlink_core::ipmsg_discovery::MAX_DATAGRAM_BYTES;
use lanlink_core::ipmsg_text::{TextEncoding, message};
use lanlink_core::peer_snapshot::SnapshotRow;
use lanlink_core::peer_table::{PeerKey, PeerState};
use lanlink_core::text_send::{MessageId, SEND_DEADLINE, SendStatus};
use lanlink_ipc::subscription::{ReceiveError, install_cli_interrupt_handler};
use lanlink_ipc::text;
use lanlink_ipc::text_subscription::TextSubscription;
use lanlink_ipc::users::{QueryResult, query};
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

#[derive(Debug, Eq, PartialEq)]
pub struct Options {
    target: String,
    json: bool,
}

pub fn parse(args: &[OsString]) -> Option<Options> {
    let (command, rest) = args.split_first()?;
    if !matches!(command.to_str()?, "sendtext" | "/sendtext") {
        return None;
    }
    let mut target = None;
    let mut stdin = false;
    let mut subscribe = false;
    let mut json = false;
    let mut args = rest.iter();
    while let Some(arg) = args.next() {
        match arg.to_str()? {
            "--stdin" if !stdin => stdin = true,
            "--subscribe" if !subscribe => subscribe = true,
            "--json" if !json => json = true,
            "--to" if target.is_none() => target = Some(args.next()?.to_str()?),
            arg if target.is_none() => target = Some(arg.strip_prefix("/to:")?),
            _ => return None,
        }
    }
    let target = target?;
    if !stdin || !subscribe || target.is_empty() || target.len() > 1100 {
        return None;
    }
    Some(Options {
        target: target.into(),
        json,
    })
}

fn read_body(input: impl Read) -> Option<String> {
    let mut bytes = Vec::new();
    input
        .take(MAX_DATAGRAM_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    let body = message(TextEncoding::Utf8, &bytes).ok()?;
    if body.trim().is_empty() {
        return None;
    }
    Some(body.to_owned())
}

fn resolve(rows: &[SnapshotRow], target: &str) -> Result<PeerKey, ErrorCode> {
    for row in rows {
        if row.peer.state != PeerState::Online {
            continue;
        }
        let key = &row.key;
        let exact = format!(
            "{}/{}/{}/{}",
            key.interface_scope,
            key.endpoint,
            row.name_hex(),
            row.host_hex()
        );
        if target == exact {
            return Ok(key.clone());
        }
    }
    Err(ErrorCode::AccessDenied)
}

fn prepare(target: &str, stop: &AtomicBool) -> Result<(TextSubscription, PeerKey), ReceiveError> {
    #[cfg(lanlink_ci_timing)]
    crate::send_timing::mark("setup");
    let TextAvailability::Active(session) = text::status("cli-send-status")? else {
        return Err(ErrorCode::AccessDenied.into());
    };
    #[cfg(lanlink_ci_timing)]
    crate::send_timing::mark("status");
    let QueryResult::Snapshot(snapshot) = query("cli-send-peer")? else {
        return Err(ErrorCode::AccessDenied.into());
    };
    #[cfg(lanlink_ci_timing)]
    crate::send_timing::mark("snapshot");
    let peer = resolve(snapshot.rows(), target)?;
    #[cfg(lanlink_ci_timing)]
    crate::send_timing::mark("resolve");
    let stream = TextSubscription::connect("cli-send-watch", session, stop)?;
    #[cfg(lanlink_ci_timing)]
    crate::send_timing::mark("subscribe");
    Ok((stream, peer))
}

fn terminal(id: MessageId, data: &TextEventData) -> Option<SendStatus> {
    match data {
        TextEventData::SendStatus(event) if event.id == id && event.status.is_terminal() => {
            Some(event.status)
        }
        _ => None,
    }
}

fn wait(
    id: MessageId,
    stream: &mut TextSubscription,
    stop: &AtomicBool,
) -> Result<SendStatus, ReceiveError> {
    let deadline = Instant::now() + SEND_DEADLINE;
    loop {
        let event = stream.receive_next(Some(deadline), stop)?;
        if let Some(status) = terminal(id, &event.data) {
            return Ok(status);
        }
    }
}

fn finish(
    id: MessageId,
    result: Result<SendStatus, ReceiveError>,
    json: bool,
    out: &mut impl Write,
    err: &mut impl Write,
) -> io::Result<u8> {
    let (status, code) = match result {
        Ok(SendStatus::AckMatched) => ("ack_matched", 0),
        Ok(SendStatus::LocalFailure) => ("local_failure", 13),
        Ok(SendStatus::ExpiredUnsent) => ("expired_unsent", 13),
        Ok(SendStatus::CancelledUnsent) => ("cancelled_unsent", 13),
        _ => ("outcome_unknown", 14),
    };
    let MessageId { session, sequence } = id;
    if json {
        writeln!(
            out,
            concat!(
                "{{\"accepted\":true,\"session\":\"{}\",",
                "\"sequence\":\"{}\",\"status\":\"{}\"}}"
            ),
            session, sequence, status
        )?;
    } else {
        writeln!(out, "Accepted session={session} sequence={sequence}")?;
        writeln!(out, "{status} (no identity, delivery or read guarantee)")?;
    }
    out.flush()?;
    if let Err(error) = result {
        return report(error, json, err);
    }
    Ok(code)
}

pub fn run(options: Options, out: &mut impl Write, err: &mut impl Write) -> io::Result<u8> {
    let json = options.json;
    let input = io::stdin().lock();
    #[cfg(lanlink_ci_prepared)]
    let input = input.take(16);
    let Some(body) = read_body(input) else {
        if json {
            writeln!(err, "{{\"ok\":false,\"error\":\"INVALID_INPUT\"}}")?;
        } else {
            writeln!(err, "Error: invalid UTF-8 text input.")?;
        }
        err.flush()?;
        return Ok(2);
    };
    let stop = match install_cli_interrupt_handler() {
        Ok(stop) => stop,
        Err(_) => return report(ErrorCode::Internal.into(), json, err),
    };
    let (mut stream, peer) = match prepare(&options.target, stop) {
        Ok(prepared) => prepared,
        Err(error) => return report(error, json, err),
    };
    #[cfg(lanlink_ci_prepared)]
    {
        // Private E3c2 controller. An EOF or malformed release never submits.
        if body.len() != 16 || !body.starts_with("fair-probe-") {
            return Ok(2);
        }
        writeln!(err, "PREPARED")?;
        err.flush()?;
        let mut gate = [0; 1];
        if io::stdin().read_exact(&mut gate).is_err() || gate[0] != b'+' {
            return Ok(2);
        }
    }
    if stop.load(Ordering::Relaxed) {
        return report(ReceiveError::Cancelled, json, err);
    }
    // Subscribe before issuing the request. Even a terminal event arriving
    // before the reply is already on this dedicated, bounded stream.
    let request = TextSendRequest {
        session: stream.session(),
        peer,
        encoding: TextEncoding::Utf8,
        body,
        request_ack: true,
    };
    let id = match text::send("cli-send-once", request) {
        Ok(id) => id,
        Err(error @ (ErrorCode::AccessDenied | ErrorCode::ResourceLimit)) => {
            return report(error.into(), json, err);
        }
        Err(error) => {
            // A lost response may conceal an accepted request.
            let (_, name) = crate::lifecycle::error_details(error);
            if json {
                writeln!(
                    err,
                    "{{\"accepted\":null,\"status\":\"outcome_unknown\",\"error\":\"{name}\"}}"
                )?;
            } else {
                writeln!(err, "Acceptance unknown ({name}). Do not retry blindly.")?;
            }
            err.flush()?;
            return Ok(14);
        }
    };
    #[cfg(lanlink_ci_timing)]
    crate::send_timing::mark("submit");
    let result = wait(id, &mut stream, stop);
    #[cfg(lanlink_ci_timing)]
    crate::send_timing::mark("terminal");
    drop(stream);
    finish(id, result, json, out, err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lanlink_core::ipc::text::events::TextSendStatusEvent;
    use lanlink_core::peer_snapshot::SnapshotSequence;
    use lanlink_core::peer_table::{PeerPolicy, PeerTable};
    use std::time::Duration;

    const ID: MessageId = MessageId {
        session: u64::MAX,
        sequence: 7,
    };

    #[test]
    fn requires_explicit_subscription_and_stdin() {
        fn args(values: &[&str]) -> Option<Options> {
            let values: Vec<_> = values.iter().copied().map(OsString::from).collect();
            parse(&values)
        }
        let options = args(&["sendtext", "--to", "key", "--stdin", "--subscribe"]);
        assert!(options.is_some());
        assert_eq!(
            options,
            args(&["/sendtext", "/to:key", "--subscribe", "--stdin"])
        );
        assert!(args(&["sendtext", "/to:key", "--stdin"]).is_none());
        assert!(args(&["sendtext", "/to:key", "--subscribe", "body"]).is_none());
        assert!(args(&["sendtext", "/to:", "--stdin", "--subscribe"]).is_none());
    }

    #[test]
    fn input_is_bounded_and_never_truncated() {
        for invalid in ["", "  \n", "a\rb", "\0"] {
            assert!(read_body(invalid.as_bytes()).is_none());
        }
        assert!(read_body(&b"\xff"[..]).is_none());
        let exact = "文".repeat(MAX_DATAGRAM_BYTES / 3) + "ab";
        assert_eq!(read_body(exact.as_bytes()), Some(exact.clone()));
        assert!(read_body((exact + "\n").as_bytes()).is_none());
    }

    #[test]
    fn target_is_the_complete_online_key() {
        let mut table = PeerTable::new(PeerPolicy::default()).unwrap();
        table
            .observe(
                Duration::ZERO,
                7,
                "192.0.2.1:2425".parse().unwrap(),
                b"1:1:a:b:1:",
            )
            .unwrap();
        let snapshot = SnapshotSequence::default().capture(&table).unwrap();
        let mut rows = snapshot.rows().to_vec();
        let exact = "7/192.0.2.1:2425/61/62";
        assert_eq!(resolve(&rows, exact), Ok(rows[0].key.clone()));
        for wrong in ["a", "7/192.0.2.1:2425/61/63", "8/192.0.2.1:2425/61/62"] {
            assert_eq!(resolve(&rows, wrong), Err(ErrorCode::AccessDenied));
        }
        rows[0].peer.state = PeerState::Stale;
        assert_eq!(resolve(&rows, exact), Err(ErrorCode::AccessDenied));
    }

    #[test]
    fn only_a_matching_terminal_event_completes_the_wait() {
        let check = |id, status| {
            let data = TextEventData::SendStatus(TextSendStatusEvent { id, status });
            terminal(ID, &data)
        };
        let ack = SendStatus::AckMatched;
        assert_eq!(check(MessageId { session: 1, ..ID }, ack), None);
        assert_eq!(check(MessageId { sequence: 8, ..ID }, ack), None);
        assert_eq!(check(ID, SendStatus::WaitingForAck), None);
        assert_eq!(check(ID, ack), Some(ack));
    }

    #[test]
    fn acceptance_survives_timeout_and_loss_without_claiming_success() {
        for (result, code) in [
            (Ok(SendStatus::AckMatched), 0),
            (Ok(SendStatus::LocalFailure), 13),
            (Ok(SendStatus::OutcomeUnknown), 14),
            (Err(ErrorCode::Timeout.into()), 5),
            (Err(ReceiveError::Disconnected), 12),
            (Err(ReceiveError::Cancelled), 130),
        ] {
            let mut out = Vec::new();
            let mut err = Vec::new();
            assert_eq!(finish(ID, result, true, &mut out, &mut err).unwrap(), code);
            let line = String::from_utf8(out).unwrap();
            assert!(line.contains("\"accepted\":true"));
            assert!(line.contains("\"session\":\"18446744073709551615\""));
            assert_eq!(line.contains("ack_matched"), code == 0);
            assert_eq!(line.contains("outcome_unknown"), code != 0 && code != 13);
            assert_eq!(err.is_empty(), result.is_ok());
        }
    }
}
