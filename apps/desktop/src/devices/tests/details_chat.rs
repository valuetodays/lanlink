use super::*;
use crate::inbox::tests::{click, receive_for_sidebar};

const OPEN: &str = "Open conversation";

fn visible(output: &egui::FullOutput, label: &str) -> bool {
    output.shapes.iter().any(|shape| match &shape.shape {
        egui::Shape::Text(text) => text.galley.text() == label,
        _ => false,
    })
}

fn frame(
    ctx: &egui::Context,
    panel: &mut DevicesPanel,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 1024.0),
        )),
        events,
        ..Default::default()
    };
    ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| panel.draw(ui));
    })
}

fn settle(ctx: &egui::Context, panel: &mut DevicesPanel) -> egui::FullOutput {
    for _ in 0..3 {
        frame(ctx, panel, vec![]);
    }
    frame(ctx, panel, vec![])
}

pub(super) fn selected(state: PeerState) -> (DevicesPanel, PeerKey) {
    let fresh = snapshot(&[state]);
    let key = fresh.rows()[0].key.clone();
    let mut panel = DevicesPanel::default();
    accept_view(&mut panel, DeviceView::Snapshot(fresh));
    panel.selected = Some(key.clone());
    (panel, key)
}

#[test]
fn opens_current_observation_without_copy_or_submission() {
    for state in [PeerState::Online, PeerState::Stale, PeerState::Offline] {
        let ctx = egui::Context::default();
        let (mut panel, key) = selected(state);
        let output = settle(&ctx, &mut panel);
        assert!(visible(&output, OPEN));
        assert!(panel.conversation.is_none());
        click(&output, OPEN, |events| {
            let output = frame(&ctx, &mut panel, events);
            assert!(output.platform_output.commands.is_empty());
        });
        let output = settle(&ctx, &mut panel);
        assert!(panel.selected.is_none());
        assert!(!visible(&output, OPEN));
        assert_eq!(panel.conversation.as_ref(), Some(&key));
        assert_eq!(panel.conversation_row().unwrap().peer.state, state);
        assert_eq!(panel.recent, [key]);
        assert_eq!(panel.inbox.enter_intents, 0);
        assert!(!visible(&output, "Send"));
        assert!(!visible(&output, "Send again"));
        if state != PeerState::Online {
            let hint = "Wait for rediscovery, then check messaging and permissions.";
            assert!(visible(&output, hint));
        }
        assert!(!panel.busy());
    }
}

#[test]
fn held_click_does_not_follow_a_different_complete_key() {
    let original = snapshot(&[PeerState::Online]).rows()[0].clone();
    let mut host = original.clone();
    host.key.sender_host.push(b'x');
    let mut name = original.clone();
    name.key.sender_name.push(b'x');
    let mut scope = original.clone();
    scope.key.interface_scope += 1;
    let mut port = original.clone();
    port.key.endpoint.set_port(2426);
    for other in [host, name, scope, port] {
        let ctx = egui::Context::default();
        let mut panel = DevicesPanel::default();
        let fresh = snapshot_rows(vec![original.clone(), other.clone()]);
        accept_view(&mut panel, DeviceView::Snapshot(fresh));
        panel.selected = Some(original.key.clone());
        let output = settle(&ctx, &mut panel);
        let mut pressed = false;
        click(&output, OPEN, |events| {
            if pressed {
                panel.selected = Some(other.key.clone());
            }
            frame(&ctx, &mut panel, events);
            pressed = true;
        });
        assert!(panel.conversation.is_none());
        assert_eq!(panel.selected.as_ref(), Some(&other.key));
        let output = settle(&ctx, &mut panel);
        click(&output, OPEN, |events| {
            frame(&ctx, &mut panel, events);
        });
        assert_eq!(panel.conversation.as_ref(), Some(&other.key));
    }
}

#[test]
fn refresh_during_click_requires_a_fresh_action() {
    let ctx = egui::Context::default();
    let (mut panel, key) = selected(PeerState::Online);
    let output = settle(&ctx, &mut panel);
    click(&output, OPEN, |events| {
        frame(&ctx, &mut panel, events);
        if panel.selected_row().is_some() {
            panel.begin_refresh();
        }
    });
    let output = settle(&ctx, &mut panel);
    assert!(visible(&output, "Refreshing device details..."));
    assert!(!visible(&output, OPEN));
    assert!(panel.conversation.is_none());
    let fresh = snapshot(&[PeerState::Stale]);
    accept_view(&mut panel, DeviceView::Snapshot(fresh));
    let output = settle(&ctx, &mut panel);
    assert!(panel.conversation.is_none());
    click(&output, OPEN, |events| {
        frame(&ctx, &mut panel, events);
    });
    assert_eq!(panel.conversation.as_ref(), Some(&key));
    assert_eq!(
        panel.conversation_row().unwrap().peer.state,
        PeerState::Stale
    );
}

#[test]
fn filtered_detail_restores_exact_retry_without_consuming_unread() {
    let ctx = egui::Context::default();
    let (mut panel, first, second) = limited_panel(&ctx);
    panel.list.query = "absent".into();
    let fresh = snapshot(&[PeerState::Online; 2]);
    accept_view(&mut panel, DeviceView::Snapshot(fresh));
    assert!(panel.list.indices().is_empty());
    panel.selected = Some(second.clone());
    receive_for_sidebar(&mut panel.inbox, &first, 1);
    receive_for_sidebar(&mut panel.inbox, &second, 2);
    let output = settle(&ctx, &mut panel);
    assert_eq!(panel.draft.text_for(&second), None);
    // Inspect the navigation action separately from the visible history.
    click(&output, OPEN, |events| {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| panel.draw_details(ctx));
    });
    assert_eq!(panel.conversation.as_ref(), Some(&second));
    assert_eq!(panel.inbox.unread(&first), 1);
    assert_eq!(panel.inbox.unread(&second), 1);
    settle(&ctx, &mut panel);
    assert!(panel.draft.retrying());
    assert_eq!(panel.draft.text_for(&second), Some("pending"));
    assert!(panel.draft.has_text(&first));
    assert_eq!(panel.inbox.unread(&first), 1);
    assert_eq!(panel.inbox.unread(&second), 0);
    assert_eq!(panel.list.query, "absent");
    assert_eq!(panel.inbox.enter_intents, 0);
}

#[test]
fn switching_from_an_existing_chat_keeps_ordinary_and_retry_drafts_separate() {
    let ctx = egui::Context::default();
    let mut panel = DevicesPanel::default();
    let mut rows = snapshot(&[PeerState::Online; 2]).rows().to_vec();
    rows[1].key.endpoint = rows[0].key.endpoint;
    rows[1].key.sender_host = b"other".to_vec();
    let a = rows[0].key.clone();
    let b = rows[1].key.clone();
    accept_view(&mut panel, DeviceView::Snapshot(snapshot_rows(rows)));
    panel.conversation = Some(a.clone());
    settle(&ctx, &mut panel);
    ctx.memory_mut(|m| m.request_focus(egui::Id::new("conversation-draft")));
    frame(
        &ctx,
        &mut panel,
        vec![egui::Event::Paste("ordinary".into())],
    );
    assert_eq!(panel.draft.text_for(&a), Some("ordinary"));

    // Exercise the actual detail control independently of floating window overlap.
    let open = |panel: &mut DevicesPanel, key: &PeerKey| {
        panel.selected = Some(key.clone());
        let details = |panel: &mut DevicesPanel, events| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| panel.draw_details(ctx))
        };
        for _ in 0..3 {
            details(panel, vec![]);
        }
        let output = details(panel, vec![]);
        assert!(!panel.clicks.click(&a, false, 0.0, 1.0));
        let popup = egui::Id::new("details-menu");
        panel.menu.open_for(&a, popup, &ctx);
        click(&output, OPEN, |events| {
            details(panel, events);
        });
        assert_eq!(panel.conversation.as_ref(), Some(key));
        assert!(panel.selected.is_none());
        assert!(!panel.menu.matches(&a, popup));
        assert!(panel.clicks.due(2.0).is_none());
        settle(&ctx, panel);
    };
    open(&mut panel, &b);
    assert_eq!(panel.draft.text_for(&b), Some(""));
    assert!(panel.draft.stage_retry(&ctx, &b, "retry"));
    open(&mut panel, &a);
    assert_eq!(panel.draft.text_for(&a), Some("ordinary"));
    assert!(!panel.draft.retrying());
    open(&mut panel, &b);
    open(&mut panel, &b);
    assert_eq!(panel.draft.text_for(&b), Some("retry"));
    assert!(panel.draft.retrying());
    assert!(panel.draft.has_text(&a));
    assert_eq!(panel.recent, [a, b]);
    assert_eq!(panel.inbox.enter_intents, 0);
}

#[test]
fn loss_of_target_before_release_never_reopens_details_or_chat() {
    let mut replacement = snapshot(&[PeerState::Online]).rows()[0].clone();
    replacement.key.sender_host.push(b'x');
    for view in [
        Some(DeviceView::Snapshot(snapshot_rows(vec![replacement]))),
        Some(DeviceView::Snapshot(snapshot(&[]))),
        Some(DeviceView::Disabled),
        Some(DeviceView::Failed(ErrorCode::AccessDenied)),
        Some(DeviceView::Failed(ErrorCode::ResourceLimit)),
        None,
    ] {
        let ctx = egui::Context::default();
        let (mut panel, _) = selected(PeerState::Online);
        let output = settle(&ctx, &mut panel);
        let mut update = Some(view);
        click(&output, OPEN, |events| {
            frame(&ctx, &mut panel, events);
            if let Some(change) = update.take() {
                match change {
                    Some(view) => accept_view(&mut panel, view),
                    None => panel.invalidate(),
                }
            }
        });
        assert!(panel.conversation.is_none());
        assert!(panel.selected.is_none());
        assert!(!visible(&settle(&ctx, &mut panel), OPEN));
        let fresh = snapshot(&[PeerState::Online]);
        accept_view(&mut panel, DeviceView::Snapshot(fresh));
        assert!(!visible(&settle(&ctx, &mut panel), OPEN));
        assert!(panel.conversation.is_none());
    }
}
