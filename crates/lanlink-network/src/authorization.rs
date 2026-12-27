//! Native IPv4 authorization lifetime. No socket is opened here.
//! A positive scope check is necessary, not sufficient, for a LAN send.

use crate::{AdapterAddress, snapshot};
use lanlink_core::discovery_policy::{
    AuthorizedInterfaces, DISCOVERY_PORT, DiscoveryAction, Ingress, InterfaceAddress,
    InterfaceSelection, Subnet,
};
use lanlink_core::ipmsg_discovery::DiscoveryMode;
use std::io;
#[cfg(any(
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "windows", target_arch = "x86_64"),
))]
use std::net::SocketAddrV4;

fn denied(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, reason)
}

fn canonical(rows: &mut [AdapterAddress]) {
    rows.sort_by(|a, b| {
        let x = a.interface;
        let y = b.interface;
        (
            x.selection.index,
            x.selection.address,
            x.selection.prefix,
            &a.adapter_id,
            x.up,
            x.broadcast_capable,
        )
            .cmp(&(
                y.selection.index,
                y.selection.address,
                y.selection.prefix,
                &b.adapter_id,
                y.up,
                y.broadcast_capable,
            ))
    });
}

/// An explicit, process-local authorization tied to one native snapshot.
/// Never persist or log the opaque identity. Revocation is permanent for
/// this instance; only a fresh explicit authorization can start another.
/// Neither a valid snapshot nor a scope check proves routing or address state.
pub struct NativeAuthorization {
    baseline: Vec<AdapterAddress>,
    selections: Vec<InterfaceSelection>,
    policy: AuthorizedInterfaces,
    revoked: bool,
}

/// Read-only eligibility check against the supplied snapshot. No OS access,
/// authorization lifetime, route validation or socket creation.
pub fn is_candidate(rows: &[AdapterAddress], selection: InterfaceSelection) -> bool {
    selection_policy(rows, &[selection]).is_ok()
}

fn selection_policy(
    rows: &[AdapterAddress],
    selections: &[InterfaceSelection],
) -> io::Result<AuthorizedInterfaces> {
    let interfaces: Vec<InterfaceAddress> = rows.iter().map(|row| row.interface).collect();
    let policy = AuthorizedInterfaces::select(&interfaces, selections)
        .map_err(|_| denied("invalid interface selection"))?;
    for selection in selections {
        let mut matches = rows
            .iter()
            .filter(|row| row.interface.selection.index == selection.index);
        let row = matches
            .next()
            .ok_or_else(|| denied("selected adapter unavailable"))?;
        // Initially forbid multiple IPv4 addresses on selected adapters.
        // Source address selection with aliases needs separate OS evidence.
        if matches.next().is_some()
            || row.adapter_id.is_empty()
            || rows.iter().any(|other| {
                other.interface.selection.index != selection.index
                    && other.adapter_id == row.adapter_id
            })
        {
            return Err(denied("ambiguous selected adapter"));
        }
    }
    Ok(policy)
}

impl NativeAuthorization {
    /// Read the OS snapshot and validate all explicitly selected rows.
    /// Empty selection grants no network scope. No interface is auto-selected.
    pub fn authorize(selections: &[InterfaceSelection]) -> io::Result<Self> {
        Self::from_rows(snapshot()?, selections)
    }

    pub(crate) fn check_review(&self, expected: &[u8]) -> io::Result<()> {
        self.require_active()?;
        if crate::desktop_review::encode(&self.baseline)? != expected {
            return Err(denied("interface review expired"));
        }
        Ok(())
    }

    fn from_rows(
        mut rows: Vec<AdapterAddress>,
        selections: &[InterfaceSelection],
    ) -> io::Result<Self> {
        let policy = selection_policy(&rows, selections)?;
        canonical(&mut rows);
        Ok(Self {
            baseline: rows,
            selections: selections.to_vec(),
            policy,
            revoked: false,
        })
    }

    #[cfg(any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "x86_64"),
    ))]
    pub(crate) fn scheduler_scope(&self) -> AuthorizedInterfaces {
        self.policy.clone()
    }

    pub fn is_revoked(&self) -> bool {
        self.revoked
    }

    /// A caller may also revoke on route failure, socket loss or shutdown.
    pub fn revoke(&mut self) {
        self.revoked = true;
    }

    fn require_active(&self) -> io::Result<()> {
        if self.revoked {
            return Err(denied("interface authorization revoked"));
        }
        Ok(())
    }

    /// Recheck the full IPv4 snapshot, including nonselected local addresses.
    /// A read failure or any observed topology change revokes the entire set.
    pub fn refresh(&mut self) -> io::Result<()> {
        self.require_active()?;
        self.refresh_rows(snapshot())
    }

    fn refresh_rows(&mut self, rows: io::Result<Vec<AdapterAddress>>) -> io::Result<()> {
        self.require_active()?;
        let mut rows = match rows {
            Ok(rows) => rows,
            Err(error) => {
                self.revoke();
                return Err(error);
            }
        };
        canonical(&mut rows);
        if rows != self.baseline {
            self.revoke();
            return Err(denied(
                "IPv4 topology changed; explicit authorization required",
            ));
        }
        Ok(())
    }

    /// Validate actual kernel ingress metadata against a fresh snapshot.
    /// This does not authenticate a remote sender.
    pub fn check_ingress(&mut self, ingress: Ingress) -> io::Result<Option<InterfaceSelection>> {
        self.refresh()?;
        Ok(self.policy.admit(ingress))
    }

    /// Scope check before a single immediate planned discovery action.
    /// No bytes are transmitted. A native next-hop/source/interface check
    /// and OS-enforced egress restriction are still required before sending.
    pub fn check_action(&mut self, action: DiscoveryAction) -> io::Result<()> {
        self.refresh()?;
        if !self.action_allowed(action) {
            return Err(denied("discovery action outside authorized scope"));
        }
        Ok(())
    }

    /// Read-only preflight for one immediate action, not a send permit.
    /// A failed native address/route check permanently revokes this instance.
    /// The caller still needs an OS-enforced egress constraint and must not
    /// cache success or infer that the actual socket will use this route.
    pub fn preflight_action(&mut self, action: DiscoveryAction) -> io::Result<()> {
        self.check_action(action)?;
        self.require_observation(crate::preflight::check(action))?;
        self.refresh()
    }

    /// Dedicated text unicast preflight, independent of discovery actions.
    /// This is only native scope/route validation; TextPolicy grants and
    /// dispatch limits must be enforced separately by the session owner.
    #[cfg(any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "x86_64"),
    ))]
    pub(crate) fn preflight_text(
        &mut self,
        interface: InterfaceSelection,
        destination: SocketAddrV4,
    ) -> io::Result<()> {
        self.refresh()?;
        if !self.text_allowed(interface, destination) {
            return Err(denied("text destination outside authorized scope"));
        }
        self.require_observation(crate::preflight::check_text(interface, *destination.ip()))?;
        self.refresh()
    }

    #[cfg(any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "x86_64"),
    ))]
    fn text_allowed(&self, interface: InterfaceSelection, destination: SocketAddrV4) -> bool {
        !self.revoked
            && self.selections.contains(&interface)
            && self.policy.admit(Ingress {
                interface_index: interface.index,
                source: destination,
                destination: SocketAddrV4::new(interface.address, DISCOVERY_PORT),
            }) == Some(interface)
    }

    fn require_observation(&mut self, observation: io::Result<()>) -> io::Result<()> {
        self.require_active()?;
        if observation.is_err() {
            self.revoke();
        }
        observation
    }

    fn action_allowed(&self, action: DiscoveryAction) -> bool {
        if self.revoked || !self.selections.contains(&action.interface) {
            return false;
        }
        let Ok(subnet) = Subnet::new(action.interface.address, action.interface.prefix) else {
            return false;
        };
        let destination = *action.destination.ip();
        if self
            .baseline
            .iter()
            .any(|row| row.interface.selection.address == destination)
        {
            return false;
        }
        match action.mode {
            DiscoveryMode::Entry | DiscoveryMode::Exit => {
                destination == subnet.broadcast() && action.destination.port() == DISCOVERY_PORT
            }
            DiscoveryMode::AnswerEntry => {
                subnet.contains_host(destination) && action.destination.port() != 0
            }
            DiscoveryMode::Absence => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, SocketAddrV4};

    fn row(index: u32, last: u8, id: u8) -> AdapterAddress {
        AdapterAddress {
            interface: InterfaceAddress {
                selection: InterfaceSelection {
                    index,
                    address: Ipv4Addr::new(192, 0, 2, last),
                    prefix: 24,
                },
                up: true,
                broadcast_capable: true,
            },
            adapter_id: vec![id],
        }
    }

    fn selected() -> InterfaceSelection {
        row(7, 10, 1).interface.selection
    }

    fn topology() -> Vec<AdapterAddress> {
        vec![row(7, 10, 1), row(8, 20, 2)]
    }

    fn action(mode: DiscoveryMode, last: u8, port: u16) -> DiscoveryAction {
        DiscoveryAction {
            interface: selected(),
            destination: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, last), port),
            mode,
        }
    }

    #[test]
    fn review_compares_full_native_baseline_before_binding() {
        let scope = NativeAuthorization::from_rows(topology(), &[selected()]).unwrap();
        let mut rows = topology();
        let baseline = crate::desktop_review::encode(&rows).unwrap();
        scope.check_review(&baseline).unwrap();
        assert!(scope.check_review(&baseline[1..]).is_err());
        rows[0].adapter_id.push(9);
        let changed = crate::desktop_review::encode(&rows).unwrap();
        assert!(scope.check_review(&changed).is_err());
        let mut other = topology();
        other[1].interface.up = false;
        let changed = crate::desktop_review::encode(&other).unwrap();
        assert!(scope.check_review(&changed).is_err());
    }

    #[test]
    fn candidate_review_shares_native_ambiguity_checks() {
        let mut rows = topology();
        assert!(is_candidate(&rows, selected()));
        for extra in [row(7, 11, 1), row(9, 10, 3), row(9, 11, 1)] {
            rows.push(extra);
            assert!(!is_candidate(&rows, selected()));
            rows.pop();
        }
        rows[0].interface.broadcast_capable = false;
        assert!(!is_candidate(&rows, selected()));
        assert!(!is_candidate(&[], selected()));
    }

    #[test]
    fn exact_explicit_selection_only_and_empty_scope() {
        let empty = NativeAuthorization::from_rows(topology(), &[]).unwrap();
        assert!(!empty.action_allowed(action(DiscoveryMode::Entry, 255, DISCOVERY_PORT)));
        let invalid = row(99, 30, 3).interface.selection;
        assert!(NativeAuthorization::from_rows(topology(), &[selected(), invalid]).is_err());
        let mut rows = topology();
        rows[0].interface.up = false;
        assert!(NativeAuthorization::from_rows(rows, &[selected()]).is_err());
        let mut rows = topology();
        rows[0].interface.broadcast_capable = false;
        assert!(NativeAuthorization::from_rows(rows, &[selected()]).is_err());
    }

    #[test]
    fn rejects_aliases_duplicate_addresses_and_ambiguous_identity() {
        let mut rows = topology();
        rows.push(row(7, 11, 1));
        assert!(NativeAuthorization::from_rows(rows, &[selected()]).is_err());
        let mut rows = topology();
        rows.push(row(9, 10, 3));
        assert!(NativeAuthorization::from_rows(rows, &[selected()]).is_err());
        let mut rows = topology();
        rows[1].adapter_id = vec![1];
        assert!(NativeAuthorization::from_rows(rows, &[selected()]).is_err());
    }

    #[test]
    fn checks_mode_destination_port_and_local_addresses() {
        let guard = NativeAuthorization::from_rows(topology(), &[selected()]).unwrap();
        assert!(guard.action_allowed(action(DiscoveryMode::Entry, 255, DISCOVERY_PORT)));
        assert!(guard.action_allowed(action(DiscoveryMode::Exit, 255, DISCOVERY_PORT)));
        assert!(guard.action_allowed(action(DiscoveryMode::AnswerEntry, 30, 12345)));
        for invalid in [
            action(DiscoveryMode::Entry, 30, DISCOVERY_PORT),
            action(DiscoveryMode::Entry, 255, 12345),
            action(DiscoveryMode::AnswerEntry, 255, DISCOVERY_PORT),
            action(DiscoveryMode::AnswerEntry, 0, DISCOVERY_PORT),
            action(DiscoveryMode::AnswerEntry, 10, DISCOVERY_PORT),
            action(DiscoveryMode::AnswerEntry, 20, DISCOVERY_PORT),
            action(DiscoveryMode::AnswerEntry, 30, 0),
            action(DiscoveryMode::Absence, 255, DISCOVERY_PORT),
            DiscoveryAction {
                interface: row(8, 20, 2).interface.selection,
                ..action(DiscoveryMode::Entry, 255, DISCOVERY_PORT)
            },
            DiscoveryAction {
                destination: SocketAddrV4::new(Ipv4Addr::BROADCAST, DISCOVERY_PORT),
                ..action(DiscoveryMode::Entry, 255, DISCOVERY_PORT)
            },
            DiscoveryAction {
                destination: SocketAddrV4::new(Ipv4Addr::new(198, 51, 100, 5), DISCOVERY_PORT),
                ..action(DiscoveryMode::AnswerEntry, 30, DISCOVERY_PORT)
            },
        ] {
            assert!(!guard.action_allowed(invalid));
        }
    }

    #[cfg(any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "x86_64"),
    ))]
    #[test]
    fn text_scope_requires_remote_unicast_not_discovery_broadcast() {
        let guard = NativeAuthorization::from_rows(topology(), &[selected()]).unwrap();
        let valid = SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 30), DISCOVERY_PORT);
        assert!(guard.text_allowed(selected(), valid));
        assert!(!guard.text_allowed(row(8, 20, 2).interface.selection, valid));
        for last in [0, 10, 20, 255] {
            assert!(!guard.text_allowed(
                selected(),
                SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, last), DISCOVERY_PORT),
            ));
        }
        assert!(!guard.text_allowed(selected(), SocketAddrV4::new(*valid.ip(), 0)));
        assert!(!guard.text_allowed(
            selected(),
            SocketAddrV4::new(Ipv4Addr::LOCALHOST, DISCOVERY_PORT)
        ));
    }

    #[test]
    fn canonical_order_does_not_revoke_but_every_observed_change_does() {
        let mut guard = NativeAuthorization::from_rows(topology(), &[selected()]).unwrap();
        let mut reordered = topology();
        reordered.reverse();
        guard.refresh_rows(Ok(reordered)).unwrap();
        assert!(!guard.is_revoked());

        let mut identity = topology();
        identity[0].adapter_id = vec![9];
        let mut address = topology();
        address[1].interface.selection.address = Ipv4Addr::new(192, 0, 2, 21);
        let mut down = topology();
        down[0].interface.up = false;
        let mut prefix = topology();
        prefix[0].interface.selection.prefix = 25;
        let mut capability = topology();
        capability[0].interface.broadcast_capable = false;
        let mut new_row = topology();
        new_row.push(row(9, 30, 3));
        let mut removed = topology();
        removed.pop();
        for changed in [
            identity, address, down, prefix, capability, new_row, removed,
        ] {
            let mut guard = NativeAuthorization::from_rows(topology(), &[selected()]).unwrap();
            assert!(guard.refresh_rows(Ok(changed)).is_err());
            assert!(guard.is_revoked());
            assert!(guard.refresh_rows(Ok(topology())).is_err());
            assert!(!guard.action_allowed(action(DiscoveryMode::Entry, 255, DISCOVERY_PORT)));
        }
    }

    #[test]
    fn native_observation_failure_revokes_even_if_later_evidence_is_good() {
        let mut guard = NativeAuthorization::from_rows(topology(), &[selected()]).unwrap();
        guard.require_observation(Ok(())).unwrap();
        assert!(!guard.is_revoked());
        let error = guard
            .require_observation(Err(io::Error::other("synthetic route failure")))
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Other);
        assert!(guard.is_revoked());
        assert!(guard.require_observation(Ok(())).is_err());
        assert!(guard.refresh_rows(Ok(topology())).is_err());
    }

    #[test]
    fn snapshot_error_and_explicit_revocation_are_sticky() {
        let mut guard = NativeAuthorization::from_rows(topology(), &[selected()]).unwrap();
        assert!(
            guard
                .refresh_rows(Err(io::Error::other("synthetic snapshot failure")))
                .is_err()
        );
        assert!(guard.is_revoked());
        assert!(guard.refresh_rows(Ok(topology())).is_err());

        let mut guard = NativeAuthorization::from_rows(topology(), &[selected()]).unwrap();
        guard.revoke();
        guard.revoke();
        assert!(guard.refresh_rows(Ok(topology())).is_err());
        assert!(!guard.action_allowed(action(DiscoveryMode::Exit, 255, DISCOVERY_PORT)));
    }
}
