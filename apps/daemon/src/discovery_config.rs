//! Explicit, process-local authorization input. No environment defaults,
//! host/user discovery, network enumeration, or persistent configuration.
use lanlink_core::discovery_policy::{InterfaceSelection, Subnet};
use lanlink_network::desktop_review::{MODE, valid_alias};
use lanlink_network::discovery_session::DiscoverySession;
use std::ffi::{OsStr, OsString};
use std::io;
use std::net::Ipv4Addr;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct Startup {
    pub background: bool,
    pub desktop: bool,
    pub discovery: Option<DiscoveryConfig>,
}

pub struct DiscoveryConfig {
    selection: InterfaceSelection,
    name: String,
    host: String,
}

pub(super) fn alias(value: &OsStr) -> Option<String> {
    let value = value.to_str()?;
    valid_alias(value).then(|| value.to_owned())
}

pub(super) fn selection(index: &OsStr, cidr: &OsStr) -> Option<InterfaceSelection> {
    let index_text = index.to_str()?;
    let index = index_text.parse::<u32>().ok()?;
    let (address, prefix_text) = cidr.to_str()?.split_once('/')?;
    let ip = address.parse::<Ipv4Addr>().ok()?;
    let prefix = prefix_text.parse::<u8>().ok()?;
    if index == 0
        || index.to_string() != index_text
        || ip.to_string() != address
        || prefix.to_string() != prefix_text
    {
        return None;
    }
    Subnet::new(ip, prefix).ok()?;
    Some(InterfaceSelection {
        index,
        address: ip,
        prefix,
    })
}

impl Startup {
    /// Only the complete foreground command grants a candidate scope.
    /// Ordinary start, background and all other arguments cannot enable it.
    pub fn parse(args: &[OsString]) -> Option<Self> {
        match args {
            [mode] if mode == "--foreground" || mode == "--background" => Some(Self {
                background: mode == "--background",
                desktop: false,
                discovery: None,
            }),
            [mode, discover, index, cidr, name, host, ack]
                if mode == "--foreground"
                    && (discover == "--discover" || discover == MODE)
                    && ack == "--ack-plaintext" =>
            {
                Some(Self {
                    background: false,
                    desktop: discover == MODE,
                    discovery: Some(DiscoveryConfig {
                        selection: selection(index, cidr)?,
                        name: alias(name)?,
                        host: alias(host)?,
                    }),
                })
            }
            _ => None,
        }
    }
}

impl DiscoveryConfig {
    /// Called only after the local IPC owner is acquired. The existing native
    /// session verifies the exact selection and transport before opening UDP.
    pub fn bind(self, review: Option<&[u8]>) -> io::Result<DiscoverySession> {
        // Candidate legacy decimal seed. Not a durable ID or a guarantee of
        // uniqueness across rapid restarts or clock changes.
        let packet_seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| io::Error::other("discovery clock unavailable"))?
            .as_secs();
        if let Some(bytes) = review {
            return DiscoverySession::bind_reviewed(
                self.selection,
                self.name.as_bytes(),
                self.host.as_bytes(),
                packet_seed,
                bytes,
            );
        }
        DiscoverySession::bind(
            &[self.selection],
            self.name.as_bytes(),
            self.host.as_bytes(),
            packet_seed,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lanlink_network::desktop_review::MAX_ALIAS_BYTES;

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(|value| OsString::from(*value)).collect()
    }

    fn enabled() -> Vec<OsString> {
        args(&[
            "--foreground",
            "--discover",
            "12",
            "192.0.2.1/24",
            "test-user",
            "test-host",
            "--ack-plaintext",
        ])
    }

    #[test]
    fn accepts_only_explicit_foreground_candidate_and_legacy_disabled() {
        for mode in ["--foreground", "--background"] {
            let startup = Startup::parse(&args(&[mode])).unwrap();
            assert_eq!(startup.background, mode == "--background");
            assert!(startup.discovery.is_none());
        }
        let startup = Startup::parse(&enabled()).unwrap();
        assert!(!startup.background);
        let discovery = startup.discovery.unwrap();
        assert_eq!(discovery.selection.index, 12);
        assert_eq!(discovery.selection.address, Ipv4Addr::new(192, 0, 2, 1));
        assert_eq!(discovery.selection.prefix, 24);
        assert_eq!(discovery.name, "test-user");
        assert_eq!(discovery.host, "test-host");
        assert!(Startup::parse(&[]).is_none());
        assert!(Startup::parse(&enabled()[..6]).is_none());
        let mut extra = enabled();
        extra.push("--discover".into());
        assert!(Startup::parse(&extra).is_none());
    }

    #[test]
    fn only_the_exact_desktop_foreground_form_requires_the_review_pipe() {
        let mut input = enabled();
        assert!(!Startup::parse(&input).unwrap().desktop);
        input[1] = MODE.into();
        assert!(Startup::parse(&input).unwrap().desktop);
        assert!(Startup::parse(&input[..6]).is_none());
        input[0] = "--background".into();
        assert!(Startup::parse(&input).is_none());
        input[0] = "--foreground".into();
        input[4] = "private user".into();
        assert!(Startup::parse(&input).is_none());
    }

    #[test]
    fn rejects_privacy_and_scope_errors_without_binding() {
        for (position, invalid) in [
            (0, "--background"),
            (1, "--DISCOVER"),
            (2, "0"),
            (2, "+12"),
            (2, "4294967296"),
            (3, "127.0.0.1/24"),
            (3, "192.0.2.0/24"),
            (3, "192.0.2.255/24"),
            (3, "192.0.2.1/15"),
            (3, "192.0.2.1/31"),
            (3, "192.0.2.1/024"),
            (3, "::1/24"),
            (4, ""),
            (4, "test:user"),
            (4, "test user"),
            (4, "测试"),
            (5, "test\n"),
            (6, "--yes"),
        ] {
            let mut input = enabled();
            input[position] = invalid.into();
            assert!(Startup::parse(&input).is_none());
        }
        let mut input = enabled();
        input[4] = "x".repeat(MAX_ALIAS_BYTES).into();
        assert!(Startup::parse(&input).is_some());
        input[4] = "x".repeat(MAX_ALIAS_BYTES + 1).into();
        assert!(Startup::parse(&input).is_none());
    }
}
