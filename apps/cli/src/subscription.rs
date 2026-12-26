//! CLI event commands; stdout is only event data.
use lanlink_core::ipc::ErrorCode;
use lanlink_core::ipc::peer_events::{encode_peer_event, event_type};
use lanlink_core::ipc::subscription::encode_event;
use lanlink_core::peer_snapshot::escape_name_bytes;
use lanlink_ipc::subscription::{
    ReceiveError, Subscription, SubscriptionEvent, install_cli_interrupt_handler,
};
use std::ffi::OsString;
use std::io::{self, Write};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Options {
    pub(super) timeout: Option<Duration>,
    pub(super) json: bool,
}

pub fn parse(args: &[OsString]) -> Option<Options> {
    let (command, rest) = args.split_first()?;
    let receive = match command.to_str()? {
        "listen" | "/listen" => false,
        "receive" | "/receive" => true,
        _ => return None,
    };
    parse_options(rest, receive)
}

pub(super) fn parse_options(rest: &[OsString], receive: bool) -> Option<Options> {
    let mut timeout = None;
    let mut json = false;
    let mut iter = rest.iter();
    while let Some(arg) = iter.next() {
        let arg = arg.to_str()?;
        if arg == "--json" || arg == "/json" || (!receive && arg == "--jsonl") {
            if json {
                return None;
            }
            json = true;
        } else if receive && timeout.is_none() {
            let raw = if arg == "--timeout" {
                iter.next()?.to_str()?
            } else if let Some(value) = arg.strip_prefix("--timeout=") {
                value
            } else {
                arg.strip_prefix("/timeout:")?
            };
            if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let seconds: u64 = raw.parse().ok()?;
            if !(1..=86_400).contains(&seconds) {
                return None;
            }
            timeout = Some(Duration::from_secs(seconds));
        } else {
            return None;
        }
    }
    if receive && timeout.is_none() {
        timeout = Some(Duration::from_secs(30));
    }
    Some(Options { timeout, json })
}

fn emit(event: SubscriptionEvent, json: bool, out: &mut impl Write) -> io::Result<()> {
    match event {
        SubscriptionEvent::Fixture(event) => {
            if json {
                out.write_all(&encode_event(
                    &event.subscription_id,
                    &event.event_id,
                    &event.text,
                )?)?;
                writeln!(out)?;
            } else {
                // Preserve the fixture text contract.
                writeln!(out, "{}", event.text.escape_debug())?;
            }
        }
        SubscriptionEvent::Peer(event) => {
            if json {
                out.write_all(&encode_peer_event(
                    &event.subscription_id,
                    &event.event_id,
                    &event.change,
                )?)?;
                writeln!(out)?;
            } else {
                let key = &event.change.key;
                writeln!(
                    out,
                    "{} scope={} endpoint={} name=\"{}\" host=\"{}\"",
                    event_type(event.change.kind),
                    key.interface_scope,
                    key.endpoint,
                    escape_name_bytes(&key.sender_name),
                    escape_name_bytes(&key.sender_host)
                )?;
            }
        }
    }
    out.flush()
}

pub(super) fn report(error: ReceiveError, json: bool, err: &mut impl Write) -> io::Result<u8> {
    let (code, name) = match error {
        ReceiveError::Protocol(error) => crate::lifecycle::error_details(error),
        ReceiveError::Disconnected => (12, "DISCONNECTED"),
        ReceiveError::Cancelled => (130, "CANCELLED"),
    };
    if json {
        writeln!(err, "{{\"ok\":false,\"error\":\"{name}\"}}")?;
    } else {
        writeln!(err, "Error: {name}")?;
    }
    err.flush()?;
    Ok(code)
}

pub fn run(options: Options, out: &mut impl Write, err: &mut impl Write) -> io::Result<u8> {
    let stop = match install_cli_interrupt_handler() {
        Ok(stop) => stop,
        Err(_) => return report(ErrorCode::Internal.into(), options.json, err),
    };
    let mut subscription =
        match Subscription::connect(&format!("cli-{}-subscribe", std::process::id()), stop) {
            Ok(subscription) => subscription,
            Err(error) => {
                let error = if stop.load(Ordering::Relaxed) {
                    ReceiveError::Cancelled
                } else {
                    error
                };
                return report(error, options.json, err);
            }
        };
    // The receive waiting budget starts after the ACK; connect and handshake
    // have independent bounded budgets identical to the lifecycle client.
    let deadline = options.timeout.map(|timeout| Instant::now() + timeout);
    loop {
        let result = subscription.receive_next(deadline, stop);
        if stop.load(Ordering::Relaxed) {
            return report(ReceiveError::Cancelled, options.json, err);
        }
        match result {
            Ok(event) => {
                emit(event, options.json, out)?;
                if options.timeout.is_some() {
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
    use lanlink_core::ipc::peer_events::PeerEvent;
    use lanlink_core::ipc::subscription::FixtureEvent;
    use lanlink_core::peer_table::{ChangeKind, PeerChange, PeerKey};

    fn options(args: &[&str]) -> Option<Options> {
        parse(&args.iter().copied().map(OsString::from).collect::<Vec<_>>())
    }

    #[test]
    fn syntax_and_timeout_bounds() {
        assert_eq!(
            options(&["/receive", "/timeout:30", "/json"]),
            options(&["receive", "--timeout", "30", "--json"])
        );
        assert_eq!(
            options(&["receive"]).unwrap().timeout,
            Some(Duration::from_secs(30))
        );
        assert_eq!(options(&["listen", "--jsonl"]).unwrap().timeout, None);
        for args in [
            vec!["receive", "--timeout", "0"],
            vec!["receive", "--timeout", "86401"],
            vec!["receive", "--timeout", "-1"],
            vec!["receive", "--timeout"],
            vec!["listen", "/timeout:1"],
            vec!["listen", "--json", "--jsonl"],
            vec!["receive", "--jsonl"],
        ] {
            assert_eq!(options(&args), None);
        }
    }

    fn peer(kind: ChangeKind) -> SubscriptionEvent {
        SubscriptionEvent::Peer(PeerEvent {
            subscription_id: "s".into(),
            event_id: "e".into(),
            change: PeerChange {
                kind,
                key: PeerKey {
                    interface_scope: 1,
                    endpoint: "192.0.2.1:2425".parse().unwrap(),
                    sender_name: b"a\\\"\xff".to_vec(),
                    sender_host: b"\xe2\x80\xae".to_vec(),
                },
            },
        })
    }

    #[test]
    fn mixed_jsonl_keeps_fixture_schema_and_peer_raw_bytes() {
        let mut out = Vec::new();
        emit(
            SubscriptionEvent::Fixture(FixtureEvent {
                subscription_id: "s".into(),
                event_id: "first".into(),
                text: "hello\nworld".into(),
            }),
            true,
            &mut out,
        )
        .unwrap();
        emit(peer(ChangeKind::Forgotten), true, &mut out).unwrap();
        assert_eq!(
            out,
            concat!(
                "{\"v\":1,\"kind\":\"event\",\"subscription_id\":\"s\",\"event_id\":\"first\",",
                "\"type\":\"fixture.message\",\"data\":{\"text\":\"hello\\nworld\"}}\n",
                "{\"v\":1,\"kind\":\"event\",\"subscription_id\":\"s\",\"event_id\":\"e\",",
                "\"type\":\"peer.forgotten\",\"data\":{\"interface_scope\":1,",
                "\"ipv4\":\"192.0.2.1\",\"port\":2425,\"name_hex\":\"615c22ff\",",
                "\"host_hex\":\"e280ae\"}}\n"
            )
            .as_bytes()
        );
    }

    #[test]
    fn peer_text_is_one_safe_line_for_every_transition() {
        for (kind, label) in [
            (ChangeKind::Discovered, "peer.discovered"),
            (ChangeKind::Updated, "peer.updated"),
            (ChangeKind::Stale, "peer.stale"),
            (ChangeKind::Offline, "peer.offline"),
            (ChangeKind::Reappeared, "peer.reappeared"),
            (ChangeKind::Forgotten, "peer.forgotten"),
        ] {
            let mut out = Vec::new();
            emit(peer(kind), false, &mut out).unwrap();
            assert_eq!(
                String::from_utf8(out).unwrap(),
                format!(
                    "{label} scope=1 endpoint=192.0.2.1:2425 name=\"a\\x5c\\x22\\xff\" host=\"\\xe2\\x80\\xae\"\n"
                )
            );
        }
    }

    #[test]
    fn output_and_terminal_codes() {
        let mut out = Vec::new();
        emit(
            SubscriptionEvent::Fixture(FixtureEvent {
                subscription_id: "s".into(),
                event_id: "e".into(),
                text: "hello\nworld".into(),
            }),
            false,
            &mut out,
        )
        .unwrap();
        assert_eq!(out, b"hello\\nworld\n");
        for (error, code) in [
            (ErrorCode::Timeout.into(), 5),
            (ErrorCode::SubscriptionOverflow.into(), 11),
            (ReceiveError::Disconnected, 12),
            (ReceiveError::Cancelled, 130),
        ] {
            let mut err = Vec::new();
            assert_eq!(report(error, true, &mut err).unwrap(), code);
            assert!(err.starts_with(b"{\"ok\":false,"));
        }
    }
}
