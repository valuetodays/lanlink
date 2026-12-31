use super::*;
use crate::inbox::tests::{click, receive_for_sidebar};

fn device_frame(
    ctx: &egui::Context,
    panel: &mut DevicesPanel,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let input = egui::RawInput {
        events,
        ..Default::default()
    };
    ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| panel.draw(ui));
    })
}

fn visible(output: &egui::FullOutput, label: &str) -> bool {
    output.shapes.iter().any(|shape| match &shape.shape {
        egui::Shape::Text(text) => text.galley.text() == label,
        _ => false,
    })
}

#[test]
fn clear_keeps_state_and_show_all_restores_sorted_rows() {
    let ctx = egui::Context::default();
    let mut panel = DevicesPanel::default();
    panel.list.query = "no matches".into();
    panel.list.filter = Filter::Online;
    panel.list.sort = Sort::Endpoint;
    let fresh = snapshot(&[PeerState::Offline, PeerState::Online]);
    accept_view(&mut panel, DeviceView::Snapshot(fresh));
    let output = device_frame(&ctx, &mut panel, vec![]);
    assert!(visible(&output, "Showing 0 of 2"));
    assert!(visible(&output, "Show all"));
    click(&output, "Clear", |events| {
        device_frame(&ctx, &mut panel, events);
    });
    assert!(panel.list.query.is_empty());
    assert_eq!(panel.list.filter, Filter::Online);
    assert_eq!(panel.list.indices(), &[1]);
    let output = device_frame(&ctx, &mut panel, vec![]);
    assert!(visible(&output, "Showing 1 of 2"));
    click(&output, "Show all", |events| {
        device_frame(&ctx, &mut panel, events);
    });
    assert_eq!(panel.list.filter, Filter::All);
    assert_eq!(panel.list.sort, Sort::Endpoint);
    assert_eq!(panel.list.indices(), &[0, 1]);
    let output = device_frame(&ctx, &mut panel, vec![]);
    assert!(visible(&output, "Showing 2 of 2"));
    assert!(!visible(&output, "Show all"));
    assert!(!panel.busy());
}

#[test]
fn show_all_preserves_bound_chat_retry_unread_and_details() {
    let ctx = egui::Context::default();
    let (mut panel, first, second) = limited_panel(&ctx);
    panel.list.query = "missing".into();
    panel.list.filter = Filter::Stale;
    panel.list.sort = Sort::Name;
    let fresh = snapshot(&[PeerState::Online; 2]);
    accept_view(&mut panel, DeviceView::Snapshot(fresh));
    panel.conversation = Some(first.clone());
    panel.draft.bind(&ctx, Some(&first));
    panel.selected = Some(second.clone());
    receive_for_sidebar(&mut panel.inbox, &second, 1);
    assert!(panel.list.indices().is_empty());
    // Isolate the count row so floating windows cannot intercept this click.
    let render = |panel: &mut DevicesPanel, events| {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| panel.draw_results(ui));
        })
    };
    let output = render(&mut panel, vec![]);
    assert!(visible(&output, "Hidden unread: 1 · Hidden drafts: 2"));
    let popup = egui::Id::new("filter-menu");
    panel.menu.open_for(&second, popup, &ctx);
    assert!(!panel.clicks.click(&second, false, 0.0, 1.0));
    click(&output, "Show all", |events| {
        render(&mut panel, events);
    });
    assert!(panel.list.query.is_empty());
    assert_eq!(panel.list.filter, Filter::All);
    assert_eq!(panel.list.sort, Sort::Name);
    assert_eq!(panel.list.indices(), &[0, 1]);
    assert!(!panel.menu.matches(&second, popup));
    assert!(panel.clicks.due(2.0).is_none());
    assert_eq!(panel.selected.as_ref(), Some(&second));
    assert_eq!(panel.conversation.as_ref(), Some(&first));
    assert!(panel.draft.retrying());
    assert!(panel.draft.text_for(&first) == Some("pending"));
    assert!(panel.draft.has_text(&second));
    assert_eq!(panel.inbox.unread(&second), 1);
    assert!(!panel.busy());
}

#[test]
fn hidden_activity_counts_messages_and_drafts_only_for_filtered_exact_keys() {
    let ctx = egui::Context::default();
    let mut panel = DevicesPanel::default();
    let mut rows = snapshot(&[PeerState::Online; 2]).rows().to_vec();
    rows[1].key.endpoint = rows[0].key.endpoint;
    rows[1].key.sender_host = b"elsewhere".to_vec();
    let shown = rows[0].key.clone();
    let hidden = rows[1].key.clone();
    let mut missing = hidden.clone();
    missing.interface_scope += 1;
    panel.list.query = " HOST ".into();
    accept_view(&mut panel, DeviceView::Snapshot(snapshot_rows(rows)));
    for key in [&shown, &hidden] {
        panel.draft.bind(&ctx, Some(key));
        assert!(panel.draft.stage_retry(&ctx, key, "test"));
    }
    panel.draft.park();
    for (number, key) in [(1, &hidden), (2, &hidden), (3, &shown), (4, &missing)] {
        receive_for_sidebar(&mut panel.inbox, key, number);
    }
    let output = device_frame(&ctx, &mut panel, vec![]);
    assert!(visible(&output, "Hidden unread: 2 · Hidden drafts: 1"));
    click(&output, "Show all", |events| {
        device_frame(&ctx, &mut panel, events);
    });
    assert!(panel.conversation.is_none());
    assert_eq!(panel.inbox.unread(&hidden), 2);
    assert_eq!(panel.inbox.unread(&shown), 1);
    assert_eq!(panel.inbox.unread(&missing), 1);
    assert_eq!(panel.draft.saved_keys().count(), 2);
    assert_eq!(panel.list.indices().len(), 2);
}

#[test]
fn show_all_cannot_apply_a_held_click_to_an_invalidated_view() {
    let ctx = egui::Context::default();
    let mut panel = DevicesPanel::default();
    panel.list.filter = Filter::Offline;
    let fresh = snapshot(&[PeerState::Online]);
    accept_view(&mut panel, DeviceView::Snapshot(fresh));
    let output = device_frame(&ctx, &mut panel, vec![]);
    let mut pressed = false;
    click(&output, "Show all", |events| {
        if pressed {
            panel.begin_refresh();
        }
        let result = device_frame(&ctx, &mut panel, events);
        if pressed {
            assert!(!visible(&result, "Show all"));
        }
        pressed = true;
    });
    panel.assert_refresh_hidden();
    for view in [
        DeviceView::Failed(ErrorCode::ResourceLimit),
        DeviceView::Disabled,
        DeviceView::Failed(ErrorCode::AccessDenied),
        DeviceView::Snapshot(snapshot(&[])),
    ] {
        accept_view(&mut panel, view);
        let output = device_frame(&ctx, &mut panel, vec![]);
        assert!(!visible(&output, "Show all"));
        let empty = "No devices match the current search and filter.";
        assert!(!visible(&output, empty));
        assert!(panel.list.indices().is_empty());
        assert_eq!(panel.list.filter, Filter::Offline);
        assert!(!panel.busy());
    }
    let fresh = snapshot(&[PeerState::Online, PeerState::Offline]);
    accept_view(&mut panel, DeviceView::Snapshot(fresh));
    assert_eq!(panel.list.indices(), &[1]);
}
