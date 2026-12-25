//! Conservative, read-only discovery route preflight.
//! Success is not permission to transmit: an OS egress constraint is still required.

use lanlink_core::discovery_policy::DiscoveryAction;
use std::io;

fn rejected() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "unsafe or ambiguous discovery route",
    )
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod platform {
    use super::*;
    use crate::linux_route::{self, AddressState, RouteKind, RouteObservation};
    use lanlink_core::discovery_policy::InterfaceSelection;
    use lanlink_core::ipmsg_discovery::DiscoveryMode;
    use std::net::Ipv4Addr;

    fn preferred(interface: InterfaceSelection, states: &[AddressState]) -> bool {
        let mut matching = states
            .iter()
            .filter(|state| state.selection.index == interface.index);
        matching
            .next()
            .is_some_and(|state| state.selection == interface && state.preferred())
            && matching.next().is_none()
    }

    fn acceptable_route(
        interface: InterfaceSelection,
        destination: Ipv4Addr,
        kind: RouteKind,
        route: &RouteObservation,
    ) -> bool {
        let source = interface.address;
        route.destination == destination
            && route.interface_index == interface.index
            && route.kind == kind
            && route.gateway.is_none()
            && !route.complex_nexthop
            && (route.source.is_some() || route.preferred_source.is_some())
            && route.source.is_none_or(|ip| ip == source)
            && route.preferred_source.is_none_or(|ip| ip == source)
    }

    fn route_kind(mode: DiscoveryMode) -> io::Result<RouteKind> {
        match mode {
            DiscoveryMode::Entry | DiscoveryMode::Exit => Ok(RouteKind::Broadcast),
            DiscoveryMode::AnswerEntry => Ok(RouteKind::Unicast),
            DiscoveryMode::Absence => Err(rejected()),
        }
    }

    fn check_route(
        interface: InterfaceSelection,
        destination: Ipv4Addr,
        kind: RouteKind,
    ) -> io::Result<()> {
        if !preferred(interface, &linux_route::address_states()?) {
            return Err(rejected());
        }
        let route = linux_route::route(interface.address, destination, interface.index)?;
        if !acceptable_route(interface, destination, kind, &route)
            || !preferred(interface, &linux_route::address_states()?)
        {
            return Err(rejected());
        }
        Ok(())
    }

    pub(super) fn check(action: DiscoveryAction) -> io::Result<()> {
        check_route(
            action.interface,
            *action.destination.ip(),
            route_kind(action.mode)?,
        )
    }

    pub(super) fn check_text(
        interface: InterfaceSelection,
        destination: Ipv4Addr,
    ) -> io::Result<()> {
        check_route(interface, destination, RouteKind::Unicast)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::preflight::tests::{action, selection};
        fn acceptable(action: DiscoveryAction, route: &RouteObservation) -> bool {
            route_kind(action.mode).is_ok_and(|kind| {
                acceptable_route(action.interface, *action.destination.ip(), kind, route)
            })
        }

        fn state() -> AddressState {
            AddressState {
                selection: selection(),
                flags: 0,
                preferred_lifetime: 60,
                valid_lifetime: 80,
            }
        }

        #[test]
        fn exact_preferred_address_without_aliases() {
            let action = action(DiscoveryMode::Entry);
            assert!(preferred(action.interface, &[state()]));
            assert!(!preferred(action.interface, &[]));
            assert!(!preferred(action.interface, &[state(), state()]));
            let mut changed = state();
            changed.selection.prefix = 25;
            assert!(!preferred(action.interface, &[changed]));
            let mut changed = state();
            changed.flags = 0x40;
            assert!(!preferred(action.interface, &[changed]));
            changed.flags = 0;
            changed.preferred_lifetime = 0;
            assert!(!preferred(action.interface, &[changed]));
        }

        fn route(action: DiscoveryAction) -> RouteObservation {
            RouteObservation {
                destination: *action.destination.ip(),
                interface_index: action.interface.index,
                source: Some(action.interface.address),
                preferred_source: None,
                gateway: None,
                kind: if action.mode == DiscoveryMode::AnswerEntry {
                    RouteKind::Unicast
                } else {
                    RouteKind::Broadcast
                },
                complex_nexthop: false,
            }
        }

        #[test]
        fn route_kind_and_source_evidence_are_required() {
            for mode in [
                DiscoveryMode::Entry,
                DiscoveryMode::Exit,
                DiscoveryMode::AnswerEntry,
            ] {
                let action = action(mode);
                let mut row = route(action);
                assert!(acceptable(action, &row));
                row.source = None;
                assert!(!acceptable(action, &row));
                row.preferred_source = Some(action.interface.address);
                assert!(acceptable(action, &row));
                row.source = Some(Ipv4Addr::LOCALHOST);
                assert!(!acceptable(action, &row));
                let mut row = route(action);
                row.kind = RouteKind::Local;
                assert!(!acceptable(action, &row));
                let mut row = route(action);
                row.interface_index += 1;
                assert!(!acceptable(action, &row));
                let mut row = route(action);
                row.destination = Ipv4Addr::LOCALHOST;
                assert!(!acceptable(action, &row));
                let mut row = route(action);
                row.gateway = Some(Ipv4Addr::new(192, 0, 2, 1));
                assert!(!acceptable(action, &row));
                let mut row = route(action);
                row.complex_nexthop = true;
                assert!(!acceptable(action, &row));
            }
        }
    }
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
mod platform {
    use super::*;
    use crate::windows_route::{self, AddressState, RouteObservation};
    use lanlink_core::discovery_policy::{DISCOVERY_PORT, InterfaceSelection, Subnet};
    use lanlink_core::ipmsg_discovery::DiscoveryMode;
    use std::net::Ipv4Addr;

    const MIB_IPPROTO_LOCAL: u32 = 2;

    fn preferred(interface: InterfaceSelection, state: AddressState) -> bool {
        state.selection == interface && state.interface_luid != 0 && state.preferred()
    }

    // Windows can mark the exact subnet broadcast host route as loopback
    // (gateway on the local host). Do not generalize this to other destinations
    // or modes. The caller still enforces native scoped UDP restrictions.
    fn local_broadcast_route(action: DiscoveryAction, route: &RouteObservation) -> bool {
        matches!(action.mode, DiscoveryMode::Entry | DiscoveryMode::Exit)
            && action.destination.port() == DISCOVERY_PORT
            && route.prefix_length == 32
            && route.protocol == MIB_IPPROTO_LOCAL
            && route.route_prefix == *action.destination.ip()
            && Subnet::new(action.interface.address, action.interface.prefix)
                .is_ok_and(|subnet| subnet.broadcast() == *action.destination.ip())
    }

    fn acceptable_route(
        interface: InterfaceSelection,
        destination: Ipv4Addr,
        state: AddressState,
        route: &RouteObservation,
        allow_loopback: bool,
    ) -> bool {
        if route.prefix_length < interface.prefix || !(16..=32).contains(&route.prefix_length) {
            return false;
        }
        let mask = u32::MAX << (32 - route.prefix_length);
        route.destination == destination
            && u32::from(route.destination) & mask == u32::from(route.route_prefix)
            && route.interface_index == interface.index
            && route.interface_luid == state.interface_luid
            && route.best_source == interface.address
            && route.next_hop.is_unspecified()
            && (!route.loopback || allow_loopback)
            && route.valid_lifetime > 0
            && route.preferred_lifetime > 0
            && route.preferred_lifetime <= route.valid_lifetime
    }

    fn acceptable(action: DiscoveryAction, state: AddressState, route: &RouteObservation) -> bool {
        matches!(
            action.mode,
            DiscoveryMode::Entry | DiscoveryMode::Exit | DiscoveryMode::AnswerEntry
        ) && acceptable_route(
            action.interface,
            *action.destination.ip(),
            state,
            route,
            local_broadcast_route(action, route),
        )
    }

    fn check_route(
        interface: InterfaceSelection,
        destination: Ipv4Addr,
        validate: impl FnOnce(AddressState, &RouteObservation) -> bool,
    ) -> io::Result<()> {
        let state = windows_route::address_state(interface)?;
        if !preferred(interface, state) {
            return Err(rejected());
        }
        let route = windows_route::route(interface.address, destination, interface.index)?;
        if !validate(state, &route) {
            return Err(rejected());
        }
        let after = windows_route::address_state(interface)?;
        if !preferred(interface, after) || after.interface_luid != state.interface_luid {
            return Err(rejected());
        }
        Ok(())
    }

    pub(super) fn check(action: DiscoveryAction) -> io::Result<()> {
        check_route(
            action.interface,
            *action.destination.ip(),
            |state, route| acceptable(action, state, route),
        )
    }

    pub(super) fn check_text(
        interface: InterfaceSelection,
        destination: Ipv4Addr,
    ) -> io::Result<()> {
        check_route(interface, destination, |state, route| {
            // Text never inherits the exact discovery broadcast loopback exception.
            acceptable_route(interface, destination, state, route, false)
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::preflight::tests::{action, selection};

        fn state() -> AddressState {
            AddressState {
                selection: selection(),
                interface_luid: 100,
                dad_state: 4,
                skip_as_source: false,
                preferred_lifetime: 60,
                valid_lifetime: 80,
            }
        }

        fn route(action: DiscoveryAction) -> RouteObservation {
            RouteObservation {
                destination: *action.destination.ip(),
                route_prefix: Ipv4Addr::new(192, 0, 2, 0),
                prefix_length: 24,
                interface_index: action.interface.index,
                interface_luid: 100,
                best_source: action.interface.address,
                next_hop: Ipv4Addr::UNSPECIFIED,
                loopback: false,
                valid_lifetime: 80,
                preferred_lifetime: 60,
                metric: 1,
                protocol: 2,
                origin: 0,
            }
        }

        #[test]
        fn exact_preferred_address_required() {
            let action = action(DiscoveryMode::Entry);
            assert!(preferred(action.interface, state()));
            let mut changed = state();
            changed.interface_luid = 0;
            assert!(!preferred(action.interface, changed));
            let mut changed = state();
            changed.skip_as_source = true;
            assert!(!preferred(action.interface, changed));
            let mut changed = state();
            changed.dad_state = 3;
            assert!(!preferred(action.interface, changed));
            let mut changed = state();
            changed.valid_lifetime = 0;
            assert!(!preferred(action.interface, changed));
        }

        #[test]
        fn exact_local_broadcast_host_route_may_be_marked_loopback() {
            for mode in [DiscoveryMode::Entry, DiscoveryMode::Exit] {
                let action = action(mode);
                let mut row = route(action);
                row.loopback = true;
                row.prefix_length = 32;
                row.route_prefix = row.destination;
                row.protocol = MIB_IPPROTO_LOCAL;
                row.valid_lifetime = u32::MAX;
                row.preferred_lifetime = u32::MAX;
                assert!(acceptable(action, state(), &row));

                row.protocol = 3;
                assert!(!acceptable(action, state(), &row));
                row.protocol = MIB_IPPROTO_LOCAL;
                row.next_hop = Ipv4Addr::new(192, 0, 2, 1);
                assert!(!acceptable(action, state(), &row));
                row.next_hop = Ipv4Addr::UNSPECIFIED;
                row.interface_index += 1;
                assert!(!acceptable(action, state(), &row));
                row.interface_index -= 1;
                row.interface_luid += 1;
                assert!(!acceptable(action, state(), &row));
                row.interface_luid -= 1;
                row.best_source = Ipv4Addr::LOCALHOST;
                assert!(!acceptable(action, state(), &row));
                row.best_source = action.interface.address;
                row.preferred_lifetime = 0;
                assert!(!acceptable(action, state(), &row));
            }
        }

        #[test]
        fn loopback_exception_rejects_other_destinations_ports_and_modes() {
            let action = action(DiscoveryMode::Entry);
            let mut row = route(action);
            row.loopback = true;
            row.prefix_length = 32;
            row.route_prefix = row.destination;
            row.protocol = MIB_IPPROTO_LOCAL;
            for destination in [
                Ipv4Addr::LOCALHOST,
                action.interface.address,
                Ipv4Addr::new(192, 0, 2, 20),
                Ipv4Addr::new(192, 0, 3, 255),
                Ipv4Addr::BROADCAST,
            ] {
                let mut changed = action;
                changed.destination.set_ip(destination);
                row.destination = destination;
                row.route_prefix = destination;
                assert!(!acceptable(changed, state(), &row));
            }
            row.destination = *action.destination.ip();
            row.route_prefix = row.destination;
            let mut changed = action;
            changed.destination.set_port(DISCOVERY_PORT - 1);
            assert!(!acceptable(changed, state(), &row));
            for mode in [DiscoveryMode::AnswerEntry, DiscoveryMode::Absence] {
                changed = action;
                changed.mode = mode;
                assert!(!acceptable(changed, state(), &row));
            }
        }

        #[test]
        fn text_route_requires_direct_non_loopback_unicast() {
            let action = action(DiscoveryMode::AnswerEntry);
            let valid = |row: &RouteObservation| {
                acceptable_route(
                    action.interface,
                    *action.destination.ip(),
                    state(),
                    row,
                    false,
                )
            };
            let mut row = route(action);
            assert!(valid(&row));
            row.loopback = true;
            row.route_prefix = row.destination;
            row.prefix_length = 32;
            assert!(!valid(&row));
            row.loopback = false;
            assert!(valid(&row));
            row.next_hop = Ipv4Addr::new(192, 0, 2, 254);
            assert!(!valid(&row));
            let mut row = route(action);
            row.interface_luid += 1;
            assert!(!valid(&row));
            let mut row = route(action);
            row.interface_index += 1;
            assert!(!valid(&row));
            let mut row = route(action);
            row.best_source = Ipv4Addr::LOCALHOST;
            assert!(!valid(&row));
            let mut row = route(action);
            row.preferred_lifetime = 0;
            assert!(!valid(&row));
            let mut row = route(action);
            row.route_prefix = Ipv4Addr::LOCALHOST;
            assert!(!valid(&row));
        }

        #[test]
        fn route_identity_prefix_source_next_hop_and_lifetime_required() {
            for mode in [
                DiscoveryMode::Entry,
                DiscoveryMode::Exit,
                DiscoveryMode::AnswerEntry,
            ] {
                let action = action(mode);
                let mut row = route(action);
                assert!(acceptable(action, state(), &row));
                row.prefix_length = 32;
                row.route_prefix = row.destination;
                assert!(acceptable(action, state(), &row));
                let mut row = route(action);
                row.interface_luid += 1;
                assert!(!acceptable(action, state(), &row));
                let mut row = route(action);
                row.interface_index += 1;
                assert!(!acceptable(action, state(), &row));
                let mut row = route(action);
                row.best_source = Ipv4Addr::LOCALHOST;
                assert!(!acceptable(action, state(), &row));
                let mut row = route(action);
                row.next_hop = Ipv4Addr::new(192, 0, 2, 1);
                assert!(!acceptable(action, state(), &row));
                let mut row = route(action);
                row.loopback = true;
                assert!(!acceptable(action, state(), &row));
                let mut row = route(action);
                row.prefix_length = 16;
                assert!(!acceptable(action, state(), &row));
                let mut row = route(action);
                row.route_prefix = Ipv4Addr::LOCALHOST;
                assert!(!acceptable(action, state(), &row));
                let mut row = route(action);
                row.preferred_lifetime = 0;
                assert!(!acceptable(action, state(), &row));
            }
        }
    }
}

pub(crate) fn check(action: DiscoveryAction) -> io::Result<()> {
    #[cfg(any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "x86_64")
    ))]
    return platform::check(action);

    #[cfg(not(any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "x86_64")
    )))]
    {
        let _ = action;
        Err(rejected())
    }
}

#[cfg(any(
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "windows", target_arch = "x86_64"),
))]
pub(crate) fn check_text(
    interface: lanlink_core::discovery_policy::InterfaceSelection,
    destination: std::net::Ipv4Addr,
) -> io::Result<()> {
    platform::check_text(interface, destination)
}

#[cfg(test)]
mod tests {
    use lanlink_core::discovery_policy::{DISCOVERY_PORT, DiscoveryAction, InterfaceSelection};
    use lanlink_core::ipmsg_discovery::DiscoveryMode;
    use std::net::{Ipv4Addr, SocketAddrV4};

    pub(super) fn selection() -> InterfaceSelection {
        InterfaceSelection {
            index: 7,
            address: Ipv4Addr::new(192, 0, 2, 10),
            prefix: 24,
        }
    }

    pub(super) fn action(mode: DiscoveryMode) -> DiscoveryAction {
        let destination = if mode == DiscoveryMode::AnswerEntry {
            Ipv4Addr::new(192, 0, 2, 20)
        } else {
            Ipv4Addr::new(192, 0, 2, 255)
        };
        DiscoveryAction {
            interface: selection(),
            destination: SocketAddrV4::new(destination, DISCOVERY_PORT),
            mode,
        }
    }
}
