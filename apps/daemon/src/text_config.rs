//! Exact foreground grammar shared with the private candidate tests.
//! Configuration alone grants neither a native scope nor text activation.
use crate::discovery_config::{alias, selection};
use lanlink_core::discovery_policy::{InterfaceSelection, Subnet};
use lanlink_core::peer_table::PeerKey;
use lanlink_core::text_policy::MAX_AUTHORIZED_PEERS;
use lanlink_network::discovery_session::DiscoverySession;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io;
use std::net::SocketAddrV4;

pub(super) struct TextCandidateConfig {
    pub(super) selection: InterfaceSelection,
    pub(super) name: String,
    pub(super) host: String,
    pub(super) allowlist: Vec<PeerKey>,
}

impl TextCandidateConfig {
    #[cfg(test)]
    pub(super) fn parse(args: &[OsString]) -> Option<Self> {
        Self::parse_mode(args, "--text-candidate")
    }

    #[cfg(target_os = "linux")]
    pub(super) fn foreground(args: &[OsString]) -> Option<Self> {
        Self::parse_mode(args, "--text")
    }

    // Both confirmations describe obligations on the operator, not facts
    // inferred from the IP range or the mere existence of a journal.
    fn parse_mode(args: &[OsString], flag: &str) -> Option<Self> {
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
            || command != flag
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
        let (peers, remainder) = args.get(9..)?.as_chunks::<4>();
        if peers.is_empty() || !remainder.is_empty() || peers.len() > MAX_AUTHORIZED_PEERS {
            return None;
        }
        let mut unique = BTreeSet::new();
        let mut allowlist = Vec::new();
        for [flag, endpoint, sender, remote_host] in peers {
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

pub(super) fn bind_source(
    config: TextCandidateConfig,
    numbers: lanlink_core::packet_journal::PersistentPacketNumbers,
) -> io::Result<DiscoverySession> {
    DiscoverySession::bind_persistent_text(
        config.selection,
        config.name.as_bytes(),
        config.host.as_bytes(),
        numbers,
        &config.allowlist,
    )
}
