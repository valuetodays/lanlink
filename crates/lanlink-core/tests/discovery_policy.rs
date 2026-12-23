//! Pure synthetic interface/packet fixtures; never sends a network packet.

use lanlink_core::discovery_policy::{
    AuthorizedInterfaces, DISCOVERY_PORT, DiscoveryScheduler, Ingress, IngressOutcome,
    InterfaceAddress, InterfaceSelection, MAX_REPLIES_PER_WINDOW, MAX_SELECTED_INTERFACES,
    MAX_SNAPSHOT_ADDRESSES, SelectionError, Subnet,
};
use lanlink_core::ipmsg_discovery::{DiscoveryMode, EnvelopeError};
use lanlink_core::peer_table::{ChangeKind, PeerPolicy, TableError};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

fn ip(last: u8) -> Ipv4Addr {
    Ipv4Addr::new(192, 0, 2, last)
}

fn selection(index: u32, address: Ipv4Addr) -> InterfaceSelection {
    InterfaceSelection {
        index,
        address,
        prefix: 24,
    }
}

fn row(selection: InterfaceSelection) -> InterfaceAddress {
    InterfaceAddress {
        selection,
        up: true,
        broadcast_capable: true,
    }
}

fn fixtures() -> [InterfaceAddress; 3] {
    [
        row(selection(1, ip(10))),
        row(selection(2, Ipv4Addr::new(198, 51, 100, 10))),
        row(selection(3, ip(11))),
    ]
}

fn configured() -> DiscoveryScheduler {
    let snapshot = fixtures();
    let auth = AuthorizedInterfaces::select(&snapshot, &[snapshot[0].selection]).unwrap();
    DiscoveryScheduler::new(auth, PeerPolicy::default()).unwrap()
}

fn at(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn ingress(last: u8) -> Ingress {
    Ingress {
        interface_index: 1,
        source: SocketAddrV4::new(ip(last), DISCOVERY_PORT),
        destination: SocketAddrV4::new(ip(255), DISCOVERY_PORT),
    }
}

fn receive(
    scheduler: &mut DiscoveryScheduler,
    ms: u64,
    from: Ingress,
    number: u64,
    command: u32,
) -> IngressOutcome {
    let packet = format!("1:{number}:synthetic:host:{command}:");
    scheduler.receive(at(ms), from, packet.as_bytes()).unwrap()
}

fn has_reply(outcome: IngressOutcome) -> bool {
    match outcome {
        IngressOutcome::Observed { reply, .. } => reply.is_some(),
        other => panic!("expected observed, got {other:?}"),
    }
}

#[test]
fn subnet_boundaries_and_invalid_prefixes() {
    let subnet = Subnet::new(Ipv4Addr::new(192, 0, 2, 5), 30).unwrap();
    assert_eq!(subnet.network(), ip(4));
    assert_eq!(subnet.broadcast(), ip(7));
    assert!(subnet.contains_host(ip(5)));
    assert!(subnet.contains_host(ip(6)));
    for addr in [ip(3), ip(4), ip(7), ip(8)] {
        assert!(!subnet.contains_host(addr));
    }
    let wide = Subnet::new(Ipv4Addr::new(192, 168, 3, 4), 16).unwrap();
    assert_eq!(wide.broadcast(), Ipv4Addr::new(192, 168, 255, 255));
    for prefix in [0, 15, 31, 32, 33, 255] {
        assert_eq!(
            Subnet::new(ip(10), prefix),
            Err(SelectionError::InvalidSubnet)
        );
    }
    for addr in [
        ip(0),
        ip(255),
        Ipv4Addr::LOCALHOST,
        Ipv4Addr::new(224, 0, 0, 1),
    ] {
        assert_eq!(Subnet::new(addr, 24), Err(SelectionError::InvalidSubnet));
    }
}

#[test]
fn selection_is_explicit_and_rejects_stale_or_ambiguous_rows() {
    let snapshot = fixtures();
    let selected = snapshot[0].selection;
    let empty = AuthorizedInterfaces::select(&snapshot, &[]).unwrap();
    assert!(empty.admit(ingress(20)).is_none());
    let auth = AuthorizedInterfaces::select(&snapshot, &[selected]).unwrap();
    assert_eq!(auth.admit(ingress(20)), Some(selected));
    let changed = InterfaceSelection {
        prefix: 25,
        ..selected
    };
    assert_eq!(
        AuthorizedInterfaces::select(&snapshot, &[changed]),
        Err(SelectionError::InterfaceUnavailable)
    );
    for unavailable in [
        InterfaceAddress {
            up: false,
            ..snapshot[0]
        },
        InterfaceAddress {
            broadcast_capable: false,
            ..snapshot[0]
        },
    ] {
        assert_eq!(
            AuthorizedInterfaces::select(&[unavailable], &[selected]),
            Err(SelectionError::InterfaceUnavailable)
        );
    }
    assert_eq!(
        AuthorizedInterfaces::select(
            &[snapshot[0], row(selection(4, selected.address))],
            &[selected]
        ),
        Err(SelectionError::AmbiguousAddress)
    );
    assert_eq!(
        AuthorizedInterfaces::select(&snapshot, &[selected, selected]),
        Err(SelectionError::DuplicateInterface)
    );
}

#[test]
fn selection_limits_and_zero_interface() {
    let selected = fixtures()[0];
    assert_eq!(
        AuthorizedInterfaces::select(&[selected; MAX_SNAPSHOT_ADDRESSES + 1], &[]),
        Err(SelectionError::SnapshotTooLarge)
    );
    assert_eq!(
        AuthorizedInterfaces::select(
            &[selected],
            &[selected.selection; MAX_SELECTED_INTERFACES + 1]
        ),
        Err(SelectionError::TooManySelections)
    );
    let zero = selection(0, ip(10));
    assert_eq!(
        AuthorizedInterfaces::select(&[row(zero)], &[zero]),
        Err(SelectionError::InterfaceUnavailable)
    );
}

#[test]
fn ingress_requires_actual_selected_interface_destination_and_remote_host() {
    let snapshot = fixtures();
    let auth = AuthorizedInterfaces::select(&snapshot, &[snapshot[0].selection]).unwrap();
    let base = ingress(20);
    assert!(auth.admit(base).is_some());
    assert!(
        auth.admit(Ingress {
            destination: SocketAddrV4::new(ip(10), DISCOVERY_PORT),
            ..base
        })
        .is_some()
    );
    for invalid in [
        Ingress {
            interface_index: 3,
            ..base
        },
        Ingress {
            interface_index: 0,
            ..base
        },
        Ingress {
            source: SocketAddrV4::new(ip(10), DISCOVERY_PORT),
            ..base
        },
        Ingress {
            source: SocketAddrV4::new(ip(11), DISCOVERY_PORT),
            ..base
        },
        Ingress {
            source: SocketAddrV4::new(ip(0), DISCOVERY_PORT),
            ..base
        },
        Ingress {
            source: SocketAddrV4::new(ip(255), DISCOVERY_PORT),
            ..base
        },
        Ingress {
            source: SocketAddrV4::new(ip(20), 0),
            ..base
        },
        Ingress {
            source: SocketAddrV4::new(Ipv4Addr::new(198, 51, 100, 20), DISCOVERY_PORT),
            ..base
        },
        Ingress {
            destination: SocketAddrV4::new(Ipv4Addr::BROADCAST, DISCOVERY_PORT),
            ..base
        },
        Ingress {
            destination: SocketAddrV4::new(ip(11), DISCOVERY_PORT),
            ..base
        },
        Ingress {
            destination: SocketAddrV4::new(ip(255), 42),
            ..base
        },
    ] {
        assert!(auth.admit(invalid).is_none());
    }
}

#[test]
fn periodic_announcement_multiple_interfaces_no_catchup_and_stop_once() {
    let snapshot = fixtures();
    let auth =
        AuthorizedInterfaces::select(&snapshot, &[snapshot[0].selection, snapshot[1].selection])
            .unwrap();
    let mut scheduler = DiscoveryScheduler::new(auth, PeerPolicy::default()).unwrap();
    let first = scheduler.tick(at(0)).unwrap();
    assert_eq!(first.actions.len(), 2);
    assert_eq!(first.actions[0].mode, DiscoveryMode::Entry);
    assert_eq!(*first.actions[0].destination.ip(), ip(255));
    assert_eq!(
        *first.actions[1].destination.ip(),
        Ipv4Addr::new(198, 51, 100, 255)
    );
    assert!(scheduler.tick(at(29_999)).unwrap().actions.is_empty());
    assert_eq!(scheduler.tick(at(30_000)).unwrap().actions.len(), 2);
    assert_eq!(scheduler.tick(at(300_000)).unwrap().actions.len(), 2);
    assert!(scheduler.tick(at(300_001)).unwrap().actions.is_empty());
    let exit = scheduler.stop(at(300_002)).unwrap();
    assert_eq!(exit.actions.len(), 2);
    assert!(exit.actions.iter().all(|a| a.mode == DiscoveryMode::Exit));
    assert!(scheduler.stop(at(300_003)).unwrap().actions.is_empty());
    assert!(scheduler.tick(at(400_000)).unwrap().actions.is_empty());
    assert_eq!(
        receive(&mut scheduler, 400_001, ingress(20), 1, 1),
        IngressOutcome::Rejected
    );
}

#[test]
fn entry_reply_is_unicast_and_no_reply_loop_or_duplicate() {
    let mut scheduler = configured();
    let from = ingress(20);
    let outcome = receive(&mut scheduler, 0, from, 1, 1);
    let IngressOutcome::Observed {
        observation,
        reply: Some(reply),
    } = outcome
    else {
        panic!("expected reply");
    };
    assert_eq!(reply.destination, from.source);
    assert_eq!(reply.interface.index, 1);
    assert_eq!(reply.mode, DiscoveryMode::AnswerEntry);
    assert_eq!(observation.changes[0].kind, ChangeKind::Discovered);
    assert!(!has_reply(receive(&mut scheduler, 1, from, 1, 1)));
    for (number, mode) in [(2, 3), (3, 4), (4, 2)] {
        assert!(!has_reply(receive(
            &mut scheduler,
            2_000,
            from,
            number,
            mode
        )));
    }
}

#[test]
fn global_rolling_limit_and_per_ip_port_churn() {
    let mut scheduler = configured();
    assert!(has_reply(receive(&mut scheduler, 0, ingress(20), 1, 1)));
    let from = Ingress {
        source: SocketAddrV4::new(ip(20), 54321),
        ..ingress(20)
    };
    assert!(!has_reply(receive(&mut scheduler, 999, from, 1, 1)));
    assert!(has_reply(receive(&mut scheduler, 1_000, from, 2, 1)));
    for i in 1..MAX_REPLIES_PER_WINDOW {
        assert!(has_reply(receive(
            &mut scheduler,
            1_000,
            ingress(20 + i as u8),
            1,
            1
        )));
    }
    assert!(!has_reply(receive(
        &mut scheduler,
        1_999,
        ingress(40),
        1,
        1
    )));
    assert!(has_reply(receive(&mut scheduler, 2_000, ingress(40), 2, 1)));
}

#[test]
fn malformed_unauthorized_and_full_table_never_reply() {
    let snapshot = fixtures();
    let auth = AuthorizedInterfaces::select(&snapshot, &[snapshot[0].selection]).unwrap();
    let policy = PeerPolicy {
        capacity: 1,
        ..PeerPolicy::default()
    };
    let mut scheduler = DiscoveryScheduler::new(auth, policy).unwrap();
    assert_eq!(
        scheduler.receive(at(0), ingress(20), b"bad").unwrap(),
        IngressOutcome::Malformed(EnvelopeError::MissingField)
    );
    let wrong = Ingress {
        interface_index: 2,
        ..ingress(20)
    };
    assert_eq!(
        receive(&mut scheduler, 0, wrong, 1, 1),
        IngressOutcome::Rejected
    );
    assert!(scheduler.peers().peers().is_empty());
    assert!(has_reply(receive(&mut scheduler, 0, ingress(20), 1, 1)));
    assert!(!has_reply(receive(
        &mut scheduler,
        1_000,
        ingress(21),
        1,
        1
    )));
    assert_eq!(scheduler.peers().peers().len(), 1);
}

#[test]
fn invalid_refresh_disables_and_forgets_without_resetting_rate() {
    let mut scheduler = configured();
    let snapshot = fixtures();
    scheduler.tick(at(0)).unwrap();
    assert!(has_reply(receive(&mut scheduler, 0, ingress(20), 1, 1)));
    let refresh = scheduler
        .refresh(at(1), &snapshot[1..], &[snapshot[0].selection])
        .unwrap();
    assert_eq!(
        refresh.selection_error,
        Some(SelectionError::InterfaceUnavailable)
    );
    assert_eq!(refresh.changes[0].kind, ChangeKind::Forgotten);
    assert!(scheduler.peers().peers().is_empty());
    assert_eq!(
        receive(&mut scheduler, 2, ingress(20), 2, 1),
        IngressOutcome::Rejected
    );
    assert!(scheduler.tick(at(3)).unwrap().actions.is_empty());
    scheduler
        .refresh(at(4), &snapshot, &[snapshot[0].selection])
        .unwrap();
    assert!(!has_reply(receive(&mut scheduler, 5, ingress(20), 3, 1)));
    assert!(scheduler.tick(at(29_999)).unwrap().actions.is_empty());
    assert_eq!(scheduler.tick(at(30_000)).unwrap().actions.len(), 1);
}

#[test]
fn monotonic_clock_and_silence_expiry() {
    let mut scheduler = configured();
    receive(&mut scheduler, 1_000, ingress(20), 1, 1);
    assert_eq!(scheduler.tick(at(999)), Err(TableError::ClockRegressed));
    let tick = scheduler.tick(at(61_000)).unwrap();
    assert_eq!(tick.changes[0].kind, ChangeKind::Stale);
    let tick = scheduler.tick(at(301_000)).unwrap();
    assert_eq!(tick.changes[0].kind, ChangeKind::Forgotten);
    assert!(scheduler.peers().peers().is_empty());
}
