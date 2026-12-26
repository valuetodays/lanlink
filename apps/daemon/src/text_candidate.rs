//! Internal foreground text candidate configuration (test build only).
//! Parsing is not native scope verification, authorization, or a grant.
//! Do not expose this entry until E3 state consumption is ready.
use crate::discovery_config::{alias, selection};
use lanlink_core::discovery_policy::{InterfaceSelection, Subnet};
use lanlink_core::peer_table::PeerKey;
use lanlink_core::text_policy::MAX_AUTHORIZED_PEERS;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::net::SocketAddrV4;

struct TextCandidateConfig {
    selection: InterfaceSelection,
    name: String,
    host: String,
    allowlist: Vec<PeerKey>,
}

impl TextCandidateConfig {
    // Both confirmations describe obligations on the operator, not facts
    // inferred from the IP range or the mere existence of a journal.
    fn parse(args: &[OsString]) -> Option<Self> {
        let [
            mode,
            command,
            index,
            cidr,
            name,
            host,
            ack,
            isolated,
            dedicated,
        ] = args.get(..9)?
        else {
            return None;
        };
        if mode != "--foreground"
            || command != "--text-candidate"
            || ack != "--ack-plaintext"
            || isolated != "--confirm-isolated-network"
            || dedicated != "--confirm-no-legacy-identity"
        {
            return None;
        }
        let selection = selection(index, cidr)?;
        let name = alias(name)?;
        let host = alias(host)?;
        let subnet = Subnet::new(selection.address, selection.prefix).ok()?;
        let peers = args.get(9..)?;
        if peers.is_empty()
            || !peers.len().is_multiple_of(4)
            || peers.len() / 4 > MAX_AUTHORIZED_PEERS
        {
            return None;
        }
        let mut unique = BTreeSet::new();
        let mut allowlist = Vec::new();
        for chunk in peers.chunks_exact(4) {
            let [flag, endpoint, sender, remote_host] = chunk else {
                return None;
            };
            if flag != "--peer" {
                return None;
            }
            let text = endpoint.to_str()?;
            let endpoint = text.parse::<SocketAddrV4>().ok()?;
            if endpoint.to_string() != text
                || endpoint.port() == 0
                || endpoint.ip() == &selection.address
                || !subnet.contains_host(*endpoint.ip())
            {
                return None;
            }
            let key = PeerKey {
                interface_scope: selection.index,
                endpoint,
                sender_name: alias(sender)?.into_bytes(),
                sender_host: alias(remote_host)?.into_bytes(),
            };
            if !unique.insert(key.clone()) {
                return None;
            }
            allowlist.push(key);
        }
        Some(Self {
            selection,
            name,
            host,
            allowlist,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{discovery_config::Startup, packet_state::Action};
    use std::net::Ipv4Addr;

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(|value| OsString::from(*value)).collect()
    }

    fn explicit() -> Vec<OsString> {
        args(&[
            "--foreground",
            "--text-candidate",
            "12",
            "192.0.2.1/24",
            "dedicated-local",
            "local-host",
            "--ack-plaintext",
            "--confirm-isolated-network",
            "--confirm-no-legacy-identity",
            "--peer",
            "192.0.2.2:2425",
            "remote",
            "remote-host",
        ])
    }

    #[test]
    fn explicit_candidate_preserves_exact_keys_but_is_not_a_public_startup() {
        let mut input = explicit();
        input.extend(args(&["--peer", "192.0.2.3:2425", "other", "other-host"]));
        let config = TextCandidateConfig::parse(&input).unwrap();
        assert_eq!(config.selection.index, 12);
        assert_eq!(config.selection.address, Ipv4Addr::new(192, 0, 2, 1));
        assert_eq!(config.selection.prefix, 24);
        assert_eq!(config.name, "dedicated-local");
        assert_eq!(config.host, "local-host");
        assert_eq!(
            config.allowlist,
            vec![
                PeerKey {
                    interface_scope: 12,
                    endpoint: "192.0.2.2:2425".parse().unwrap(),
                    sender_name: b"remote".to_vec(),
                    sender_host: b"remote-host".to_vec(),
                },
                PeerKey {
                    interface_scope: 12,
                    endpoint: "192.0.2.3:2425".parse().unwrap(),
                    sender_name: b"other".to_vec(),
                    sender_host: b"other-host".to_vec(),
                },
            ]
        );
        assert!(Startup::parse(&input).is_none());
        assert!(Action::parse(&input).is_none());
        assert!(TextCandidateConfig::parse(&args(&["--foreground"])).is_none());
    }

    #[test]
    fn rejects_missing_confirmation_background_and_legacy_alias_options() {
        for (position, invalid) in [
            (0, "--background"),
            (1, "--discover"),
            (2, "0"),
            (3, "127.0.0.1/24"),
            (4, "alias with space"),
            (5, "host:bad"),
            (6, "--yes"),
            (7, "--yes"),
            (8, "--confirm-new-namespace"),
            (9, "--allow"),
            (11, "remote:bad"),
            (12, "*"),
        ] {
            let mut input = explicit();
            input[position] = invalid.into();
            assert!(TextCandidateConfig::parse(&input).is_none());
        }
        for length in 0..explicit().len() {
            assert!(TextCandidateConfig::parse(&explicit()[..length]).is_none());
        }
    }

    #[test]
    fn rejects_noncanonical_outside_local_and_broadcast_peers() {
        for invalid in [
            "192.0.2.1:2425",
            "192.0.2.0:2425",
            "192.0.2.255:2425",
            "192.0.3.2:2425",
            "192.0.2.2:0",
            "192.0.2.2:02425",
            "192.0.2.2",
            "[::1]:2425",
        ] {
            let mut input = explicit();
            input[10] = invalid.into();
            assert!(TextCandidateConfig::parse(&input).is_none());
        }
    }

    #[test]
    fn allowlist_is_bounded_and_duplicate_exact_keys_are_rejected() {
        let mut duplicate = explicit();
        duplicate.extend_from_slice(&explicit()[9..]);
        assert!(TextCandidateConfig::parse(&duplicate).is_none());
        let mut input = explicit()[..9].to_vec();
        for index in 0..MAX_AUTHORIZED_PEERS {
            input.extend([
                OsString::from("--peer"),
                OsString::from(format!("192.0.2.{}:2425", index + 2)),
                OsString::from("remote"),
                OsString::from("remote-host"),
            ]);
        }
        assert_eq!(
            TextCandidateConfig::parse(&input).unwrap().allowlist.len(),
            MAX_AUTHORIZED_PEERS
        );
        input.extend(args(&["--peer", "192.0.2.200:2425", "extra", "extra-host"]));
        assert!(TextCandidateConfig::parse(&input).is_none());
    }
}
