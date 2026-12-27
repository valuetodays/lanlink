//! Only the Linux private namespace controller may run this positive case.
use super::*;
use crate::inbox::tests::private_receive::private_scope;
use lanlink_core::ipc::ErrorCode;
use lanlink_core::ipc::text::TextAvailability;
use lanlink_ipc::users::{self, QueryResult};
use lanlink_ipc::{Method, request, text};
use std::io::Write;
use std::path::Path;

fn barrier(marker: &str) {
    println!("{marker}");
    io::stdout().flush().unwrap();
    let mut line = String::new();
    io::stdin().read_line(&mut line).unwrap();
    assert_eq!(line.trim(), "continue");
}

fn tap(network: &mut Network, label: &str) {
    let ctx = egui::Context::default();
    let mut frame = |events| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(680.0, 900.0),
            )),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| network.draw(ui));
        })
    };
    frame(vec![]);
    let output = frame(vec![]);
    click(&output, label, |events| {
        frame(events);
    });
}

fn until(network: &mut Network, done: impl Fn(&Manager) -> bool) {
    let end = Instant::now() + Duration::from_secs(14);
    loop {
        network.manager.poll();
        if done(&network.manager) {
            return;
        }
        assert!(Instant::now() < end, "{}", network.manager.notice);
        thread::sleep(Duration::from_millis(20));
    }
}

fn review(network: &mut Network, index: u32) {
    assert_eq!(
        request(Method::Status, "before-review"),
        Err(ErrorCode::NotRunning)
    );
    tap(network, "List interfaces");
    wait(network);
    tap(network, &format!("Index {index}   192.0.2.1/24"));
    tap(network, "Recheck selection");
    wait(network);
    assert!(network.review.verified);
    network.consent.name = "fixture".into();
    network.consent.host = "host".into();
    tap(network, "Start discovery Daemon");
    assert!(!network.manager.busy());
    assert_eq!(
        request(Method::Status, "before-consent"),
        Err(ErrorCode::NotRunning)
    );
}

fn confirm(network: &mut Network) {
    tap(
        network,
        "I am authorized on this subnet and accept unauthenticated plaintext.",
    );
    assert!(network.consent.accepted);
    tap(network, "Start discovery Daemon");
    assert!(!network.consent.accepted && !network.review.verified);
}

fn stop(network: &mut Network) {
    tap(network, "Stop this discovery Daemon");
    until(network, |manager| !manager.busy());
    assert!(network.manager.notice.contains("has exited"));
    assert_eq!(
        request(Method::Status, "after-stop"),
        Err(ErrorCode::NotRunning)
    );
}

#[test]
#[ignore = "requires isolated network, mounts, fixture peers and sibling Release Daemon"]
fn launch_and_revoke() {
    let index = private_scope();
    let exe = std::env::current_exe().unwrap();
    assert_eq!(exe, Path::new("/tmp/discovery-pair/desktop-test"));
    let mut network = Network::default();
    review(&mut network, index);
    barrier("REVIEWED");
    confirm(&mut network);
    until(&mut network, |manager| !manager.busy());
    assert_eq!(network.manager.notice, "Discovery UDP port unavailable.");
    barrier("CONFLICT");
    for revoke in [false, true] {
        review(&mut network, index);
        confirm(&mut network);
        until(&mut network, |manager| manager.can_stop || !manager.busy());
        assert!(network.manager.can_stop, "{}", network.manager.notice);
        assert_eq!(text::status("no-text"), Ok(TextAvailability::Disabled));
        if revoke {
            barrier("SECOND_READY");
            until(&mut network, |manager| manager.notice.contains("revoked"));
            assert!(matches!(users::query("revoked"), Ok(QueryResult::Disabled)));
        } else {
            barrier("FIRST_READY");
            assert!(matches!(
                users::query("discovered"),
                Ok(QueryResult::Snapshot(ref view)) if view.total() == 1
            ));
        }
        stop(&mut network);
        if !revoke {
            barrier("STOPPED");
        }
    }
}
