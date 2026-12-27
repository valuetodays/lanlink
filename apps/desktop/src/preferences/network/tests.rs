use super::*;
use crate::inbox::tests::click;
use crate::preferences::editor::{Action, Editor};
use crate::preferences::model::Preferences;
use lanlink_core::discovery_policy::InterfaceAddress;
use std::net::Ipv4Addr;
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn row(index: u32, last: u8) -> AdapterAddress {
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
        adapter_id: vec![last],
    }
}

pub(super) fn sample() -> Vec<AdapterAddress> {
    vec![row(7, 10), row(8, 20)]
}

fn selected() -> Review {
    let mut review = Review::default();
    review.replace(Ok(Catalog::new(sample())));
    assert!(review.selected.is_none());
    review.selected = Some(row(7, 10).interface.selection);
    review
}

fn wait(network: &mut Network) {
    let limit = Instant::now() + Duration::from_secs(5);
    while network.pending.is_some() {
        assert!(Instant::now() < limit);
        network.poll();
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn recheck_invalidates_same_address_on_a_different_adapter_or_changed_topology() {
    let mut review = selected();
    review.replace(Ok(Catalog::new(sample())));
    assert!(review.selected.is_some());
    assert!(review.notice.contains("unchanged"));
    for change in 0..6 {
        let mut rows = sample();
        match change {
            0 => rows[0].adapter_id = vec![99],
            1 => rows[0].interface.selection.prefix = 25,
            2 => rows[0].interface.selection.index = 9,
            3 => rows[0].interface.up = false,
            4 => rows[1].interface.selection.address = Ipv4Addr::new(192, 0, 2, 30),
            _ => rows.clear(),
        }
        let mut review = selected();
        review.replace(Ok(Catalog::new(rows)));
        assert!(review.selected.is_none());
        assert!(review.notice.contains("changed"));
    }
}

#[test]
fn failed_recheck_discards_previous_rows_and_private_error() {
    let mut network = Network {
        review: selected(),
        ..Default::default()
    };
    network.start(true, || Err(io::Error::other("private-adapter-fixture")));
    wait(&mut network);
    assert!(network.review.selected.is_none());
    assert!(network.review.catalog.is_none());
    assert!(!network.review.notice.contains("private-adapter-fixture"));
    network.start(true, || panic!("cannot recheck without selection"));
    assert!(network.pending.is_none());
}

#[test]
fn cancelled_scan_is_single_flight_and_cannot_repopulate_the_next_page() {
    let mut network = Network::default();
    let (tx, rx) = mpsc::channel();
    network.start(false, move || {
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        Ok(sample())
    });
    network.clear();
    network.start(false, || panic!("second job"));
    tx.send(()).unwrap();
    wait(&mut network);
    assert!(network.review.catalog.is_none());
    assert!(network.review.notice.is_empty());
    network.start(false, || Ok(sample()));
    wait(&mut network);
    assert!(network.review.catalog.is_some());
    assert!(network.review.selected.is_none());
}

#[test]
fn native_read_only_scan_has_no_default_and_prints_no_addresses() {
    let mut network = Network::default();
    network.start(false, snapshot);
    wait(&mut network);
    assert!(network.review.catalog.is_some());
    assert!(network.review.selected.is_none());
}

fn press(ctx: &egui::Context, editor: &mut Editor, network: &mut Network, label: &str) {
    let mut frame = |events| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(680.0, 540.0),
            )),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            let action = editor.show(ctx, false, None, network);
            assert!(matches!(action, Action::None));
        })
    };
    frame(vec![]);
    frame(vec![]);
    let output = frame(vec![]);
    click(&output, label, |events| {
        frame(events);
    });
}

#[test]
fn network_tab_requires_a_click_and_never_serializes_the_selection() {
    let ctx = egui::Context::default();
    let mut editor = Editor::new(Preferences::default(), 1);
    let original = editor.draft.encode().unwrap();
    let mut network = Network {
        daemon: "Discovery disabled".to_owned(),
        ..Default::default()
    };
    press(&ctx, &mut editor, &mut network, "Network");
    assert!(network.pending.is_none() && network.review.catalog.is_none());
    let mut rows = sample();
    rows[0].interface.up = false;
    network.review.replace(Ok(Catalog::new(rows)));
    press(&ctx, &mut editor, &mut network, "Index 7   192.0.2.10/24");
    assert!(network.review.selected.is_none());
    press(&ctx, &mut editor, &mut network, "Index 8   192.0.2.20/24");
    let choice = row(8, 20).interface.selection;
    assert_eq!(network.review.selected, Some(choice));
    assert_eq!(editor.draft.encode().unwrap(), original);
    press(&ctx, &mut editor, &mut network, "Profile");
    assert!(network.review.selected.is_none());
    assert!(network.review.catalog.is_none());
}

#[test]
fn explicit_consent_is_single_use_and_requires_unchanged_recheck() {
    let mut network = Network {
        review: selected(),
        ..Default::default()
    };
    network.consent.name = "fixture".into();
    network.consent.host = "test-host".into();
    network.consent.accepted = true;
    assert!(network.take_request().is_none());
    network.start(true, || Ok(sample()));
    wait(&mut network);
    assert!(network.review.verified && !network.consent.accepted);
    network.consent.name = "fixture".into();
    network.consent.host = "test-host".into();
    assert!(network.take_request().is_none());
    network.consent.accepted = true;
    network.consent.host = "invalid host".into();
    assert!(network.take_request().is_none());
    network.consent.host = "test-host".into();
    let request = network.take_request().unwrap();
    assert_eq!(request.choice, row(7, 10).interface.selection);
    assert!(network.take_request().is_none());
    assert!(network.consent.name.is_empty() && !network.consent.accepted);
}

#[test]
fn changing_pages_drops_review_and_consent_together() {
    let ctx = egui::Context::default();
    let mut editor = Editor::new(Preferences::default(), 2);
    let mut network = Network::default();
    press(&ctx, &mut editor, &mut network, "Network");
    network.review = selected();
    network.review.replace(Ok(Catalog::new(sample())));
    network.consent.name = "public".into();
    network.consent.host = "demo".into();
    network.consent.accepted = true;
    press(&ctx, &mut editor, &mut network, "Profile");
    assert!(network.consent.name.is_empty() && network.consent.host.is_empty());
    assert!(!network.consent.accepted && !network.review.verified);
    assert!(network.take_request().is_none() && !network.manager.busy());
}

#[cfg(target_os = "linux")]
mod private_discovery;
