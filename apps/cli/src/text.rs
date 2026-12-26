//! Explicit text commands use a separate stream from discovery events.
use crate::subscription::{Options, report};
use lanlink_core::ipc::ErrorCode;
use lanlink_core::ipc::text::TextAvailability;
use lanlink_core::ipc::text::events::{TextEvent, TextEventData, encode_text_event};
use lanlink_core::peer_snapshot::escape_name_bytes;
use lanlink_ipc::subscription::{ReceiveError, install_cli_interrupt_handler};
use lanlink_ipc::text;
use lanlink_ipc::text_subscription::TextSubscription;
use std::io::{self, Write};
use std::sync::atomic::Ordering;
use std::time::Instant;

fn show(state: TextAvailability, json: bool, out: &mut impl Write) -> io::Result<()> {
    let (name, session) = match state {
        TextAvailability::Disabled => ("disabled", None),
        TextAvailability::Pending => ("pending", None),
        TextAvailability::Active(id) => ("active", Some(id)),
        TextAvailability::Closed => ("closed", None),
    };
    if json {
        let session = session.map_or_else(|| "null".into(), |id| format!("\"{id}\""));
        writeln!(
            out,
            "{{\"ok\":true,\"state\":\"{name}\",\"session\":{session}}}"
        )?;
    } else if let Some(id) = session {
        writeln!(out, "Text: {name} session={id}")?;
    } else {
        writeln!(out, "Text: {name}")?;
    }
    out.flush()
}

pub fn status(json: bool, out: &mut impl Write, err: &mut impl Write) -> io::Result<u8> {
    match text::status("cli-text-status") {
        Ok(state) => {
            show(state, json, out)?;
            Ok(0)
        }
        Err(error) => report(error.into(), json, err),
    }
}

fn select(
    state: TextAvailability,
    candidate: impl FnOnce() -> Result<u64, ErrorCode>,
) -> Result<u64, ErrorCode> {
    match state {
        TextAvailability::Active(id) => Ok(id),
        TextAvailability::Pending => candidate(),
        TextAvailability::Disabled | TextAvailability::Closed => Err(ErrorCode::AccessDenied),
    }
}

fn emit(event: &TextEvent, json: bool, out: &mut impl Write) -> io::Result<bool> {
    let TextEventData::Received(message) = &event.data else {
        return Ok(false);
    };
    if json {
        out.write_all(&encode_text_event(
            &event.subscription_id,
            &event.event_id,
            &event.data,
        )?)?;
        writeln!(out)?;
    } else {
        let peer = &message.peer;
        writeln!(
            out,
            "scope={} endpoint={} name=\"{}\" host=\"{}\" text=\"{}\"",
            peer.interface_scope,
            peer.endpoint,
            escape_name_bytes(&peer.sender_name),
            escape_name_bytes(&peer.sender_host),
            message.body.escape_debug()
        )?;
    }
    out.flush()?;
    Ok(true)
}

pub fn stream(options: Options, out: &mut impl Write, err: &mut impl Write) -> io::Result<u8> {
    let stop = match install_cli_interrupt_handler() {
        Ok(stop) => stop,
        Err(_) => return report(ErrorCode::Internal.into(), options.json, err),
    };
    let open = || -> Result<TextSubscription, ReceiveError> {
        let state = text::status("cli-text-check")?;
        let session = select(state, || text::candidate("cli-text-candidate"))?;
        TextSubscription::connect("cli-text-subscribe", session, stop)
    };
    let mut subscription = match open() {
        Ok(subscription) => subscription,
        Err(_) if stop.load(Ordering::Relaxed) => {
            return report(ReceiveError::Cancelled, options.json, err);
        }
        Err(error) => return report(error, options.json, err),
    };
    let deadline = options.timeout.map(|timeout| Instant::now() + timeout);
    loop {
        let next = subscription.receive_next(deadline, stop);
        if stop.load(Ordering::Relaxed) {
            return report(ReceiveError::Cancelled, options.json, err);
        }
        match next {
            Ok(event) => {
                if emit(&event, options.json, out)? && deadline.is_some() {
                    return Ok(0);
                }
            }
            Err(error) => return report(error, options.json, err),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, parse};
    use lanlink_core::ipc::text::events::{TextReceivedEvent, TextSendStatusEvent};
    use lanlink_core::ipmsg_text::TextEncoding;
    use lanlink_core::peer_table::PeerKey;
    use lanlink_core::text_send::{MessageId, SendStatus};

    #[test]
    fn text_commands_are_separate_and_strict() {
        assert_eq!(
            parse(&["/textstatus".into(), "--json".into()]),
            Some(Command::TextStatus(true))
        );
        assert!(matches!(
            parse(&["listentext".into(), "--jsonl".into()]),
            Some(Command::TextStream(Options { timeout: None, .. }))
        ));
        assert!(matches!(
            parse(&["/receivetext".into(), "/timeout:1".into()]),
            Some(Command::TextStream(Options {
                timeout: Some(_),
                ..
            }))
        ));
        for (name, invalid) in [
            ("listen", "--text"),
            ("textstatus", "--jsonl"),
            ("listentext", "/timeout:1"),
            ("receivetext", "--jsonl"),
            ("receivetext", "/timeout:0"),
        ] {
            assert_eq!(parse(&[name.into(), invalid.into()]), None);
        }
    }

    #[test]
    fn only_pending_can_request_a_candidate() {
        use TextAvailability::*;
        for state in [Disabled, Closed] {
            assert_eq!(select(state, || panic!()), Err(ErrorCode::AccessDenied));
        }
        assert_eq!(select(Active(7), || panic!()), Ok(7));
        assert_eq!(select(Pending, || Ok(8)), Ok(8));
        assert_eq!(
            select(Pending, || Err(ErrorCode::Timeout)),
            Err(ErrorCode::Timeout)
        );
    }

    #[test]
    fn status_json_keeps_the_full_session() {
        let mut out = Vec::new();
        show(TextAvailability::Pending, true, &mut out).unwrap();
        show(TextAvailability::Active(u64::MAX), true, &mut out).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            concat!(
                "{\"ok\":true,\"state\":\"pending\",\"session\":null}\n",
                "{\"ok\":true,\"state\":\"active\",\"session\":\"18446744073709551615\"}\n"
            )
        );
    }

    #[test]
    fn only_inbound_text_produces_a_line() {
        let mut event = TextEvent {
            subscription_id: "sub-1".into(),
            event_id: "e-1".into(),
            data: TextEventData::SendStatus(TextSendStatusEvent {
                id: MessageId {
                    session: 9,
                    sequence: 2,
                },
                status: SendStatus::AckMatched,
            }),
        };
        let mut out = Vec::new();
        assert!(!emit(&event, true, &mut out).unwrap());
        assert!(out.is_empty());
        event.data = TextEventData::Received(TextReceivedEvent {
            session: 9,
            peer: PeerKey {
                interface_scope: 7,
                endpoint: "192.0.2.1:2425".parse().unwrap(),
                sender_name: b"peer".to_vec(),
                sender_host: b"host".to_vec(),
            },
            packet_number: 5,
            encoding: TextEncoding::Utf8,
            request_ack: true,
            body: "hello\n你好".into(),
        });
        for json in [true, false] {
            out.clear();
            assert!(emit(&event, json, &mut out).unwrap());
            let line = std::str::from_utf8(&out).unwrap();
            assert_eq!(line.lines().count(), 1);
            assert!(line.contains("hello\\n你好"));
            assert_eq!(line.contains("text.received"), json);
        }
    }
}
