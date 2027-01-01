use super::*;
use crate::inbox::tests::{click, receive_for_sidebar};

const IP: &str = "Copy IP address";
const ENDPOINT: &str = "Copy endpoint";
const IP_NOTICE: &str = "IP address copy requested";
const ENDPOINT_NOTICE: &str = "Endpoint copy requested";

fn details(
    ctx: &egui::Context,
    panel: &mut DevicesPanel,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let input = egui::RawInput {
        events,
        ..Default::default()
    };
    ctx.run(input, |ctx| {
        panel.draw_details(ctx);
        panel.draw_toast(ctx);
    })
}

fn label_pos(output: &egui::FullOutput, label: &str) -> Option<egui::Pos2> {
    output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos),
        _ => None,
    })
}

fn idle(ctx: &egui::Context, panel: &mut DevicesPanel) -> egui::FullOutput {
    let mut output = egui::FullOutput::default();
    for _ in 0..4 {
        output = details(ctx, panel, vec![]);
        assert!(output.platform_output.commands.is_empty());
    }
    output
}

fn check_click(ctx: &egui::Context, panel: &mut DevicesPanel, label: &str, expected: &str) {
    let output = idle(ctx, panel);
    let mut pressed = false;
    click(&output, label, |events| {
        let output = details(ctx, panel, events);
        let commands = &output.platform_output.commands;
        if pressed {
            assert!(matches!(
                commands.as_slice(),
                [egui::OutputCommand::CopyText(value)] if value == expected
            ));
        } else {
            assert!(commands.is_empty());
        }
        pressed = true;
    });
    let output = idle(ctx, panel);
    assert_eq!(label_pos(&output, IP_NOTICE).is_some(), label == IP);
    let endpoint_notice = label_pos(&output, ENDPOINT_NOTICE);
    assert_eq!(endpoint_notice.is_some(), label == ENDPOINT);
    assert!(label_pos(&output, "Open conversation").is_some());
}

fn interrupted(
    ctx: &egui::Context,
    panel: &mut DevicesPanel,
    label: &str,
    change: impl FnOnce(&mut DevicesPanel),
) {
    let output = idle(ctx, panel);
    let mut change = Some(change);
    click(&output, label, |events| {
        let output = details(ctx, panel, events);
        assert!(output.platform_output.commands.is_empty());
        if let Some(change) = change.take() {
            change(panel);
        }
    });
    let output = idle(ctx, panel);
    assert!(label_pos(&output, IP_NOTICE).is_none());
    assert!(label_pos(&output, ENDPOINT_NOTICE).is_none());
}

#[test]
fn only_explicit_numeric_requests_for_every_state() {
    for state in [PeerState::Online, PeerState::Stale, PeerState::Offline] {
        let ctx = egui::Context::default();
        let (mut panel, key) = super::details_chat::selected(state);
        check_click(&ctx, &mut panel, IP, "192.0.2.1");
        check_click(&ctx, &mut panel, ENDPOINT, "192.0.2.1:2425");
        assert_eq!(panel.selected.as_ref(), Some(&key));
        assert!(panel.conversation.is_none());
        assert_eq!(panel.inbox.enter_intents, 0);
        assert!(!panel.busy());
    }
}

#[test]
fn hidden_target_preserves_existing_chat_drafts_and_unread() {
    let ctx = egui::Context::default();
    let (mut panel, first, second) = limited_panel(&ctx);
    panel.list.filter = Filter::Offline;
    panel.list.sort = Sort::Endpoint;
    panel.list.query = "absent".into();
    let fresh = snapshot(&[PeerState::Online; 2]);
    accept_view(&mut panel, DeviceView::Snapshot(fresh));
    assert!(panel.list.indices().is_empty());
    panel.selected = Some(second.clone());
    panel.conversation = Some(first.clone());
    panel.draft.bind(&ctx, Some(&first));
    receive_for_sidebar(&mut panel.inbox, &first, 1);
    receive_for_sidebar(&mut panel.inbox, &second, 2);
    assert!(!panel.clicks.click(&first, false, 0.0, 1.0));
    check_click(&ctx, &mut panel, ENDPOINT, "192.0.2.2:2425");
    assert!(panel.clicks.due(2.0).is_none());
    assert_eq!(panel.selected.as_ref(), Some(&second));
    assert_eq!(panel.conversation.as_ref(), Some(&first));
    assert_eq!(panel.draft.text_for(&first), Some("pending"));
    assert!(panel.draft.retrying());
    assert!(panel.draft.has_text(&second));
    assert_eq!(panel.inbox.unread(&first), 1);
    assert_eq!(panel.inbox.unread(&second), 1);
    assert_eq!(panel.list.query, "absent");
    assert_eq!(panel.list.sort, Sort::Endpoint);
    assert_eq!(panel.list.filter, Filter::Offline);
}

#[test]
fn held_copy_never_transfers_to_another_key() {
    let row = snapshot(&[PeerState::Online]).rows()[0].clone();
    let mut host = row.clone();
    host.key.sender_host.push(b'x');
    let mut name = row.clone();
    name.key.sender_name.push(b'x');
    let mut scope = row.clone();
    scope.key.interface_scope += 1;
    let mut port = row.clone();
    port.key.endpoint.set_port(2426);
    let mut ip = row.clone();
    ip.key.endpoint.set_ip(Ipv4Addr::new(192, 0, 2, 9));
    for other in [host, name, scope, port, ip] {
        for label in [IP, ENDPOINT] {
            let ctx = egui::Context::default();
            let mut panel = DevicesPanel::default();
            let fresh = snapshot_rows(vec![row.clone(), other.clone()]);
            accept_view(&mut panel, DeviceView::Snapshot(fresh));
            panel.selected = Some(row.key.clone());
            interrupted(&ctx, &mut panel, label, |panel| {
                panel.selected = Some(other.key.clone());
            });
            let address = other.key.endpoint.to_string();
            check_click(&ctx, &mut panel, ENDPOINT, &address);
        }
    }
}

#[test]
fn refresh_invalidates_a_press_even_if_the_same_key_is_back_at_release() {
    for immediate in [false, true] {
        let ctx = egui::Context::default();
        let (mut panel, key) = super::details_chat::selected(PeerState::Online);
        let fresh = DeviceView::Snapshot(snapshot(&[PeerState::Stale]));
        interrupted(&ctx, &mut panel, IP, |panel| {
            panel.begin_refresh();
            if !immediate {
                let queued = idle(&ctx, panel);
                assert!(label_pos(&queued, IP).is_none());
                let (tx, rx) = sync_channel(1);
                panel.pending = Some(rx);
                panel.poll();
                let busy = idle(&ctx, panel);
                assert!(label_pos(&busy, ENDPOINT).is_none());
                tx.send(Reading {
                    view: fresh,
                    log_failed: false,
                })
                .unwrap();
                panel.poll();
            } else {
                accept_view(panel, fresh);
            }
        });
        assert_eq!(panel.selected.as_ref(), Some(&key));
        check_click(&ctx, &mut panel, IP, "192.0.2.1");
    }
}

#[test]
fn invalidation_and_recovery_do_not_replay_copy() {
    let mut other = snapshot(&[PeerState::Online]).rows()[0].clone();
    other.key.sender_host.push(b'x');
    for view in [
        Some(DeviceView::Snapshot(snapshot_rows(vec![other]))),
        Some(DeviceView::Snapshot(snapshot(&[]))),
        Some(DeviceView::Disabled),
        Some(DeviceView::Failed(ErrorCode::AccessDenied)),
        Some(DeviceView::Failed(ErrorCode::ResourceLimit)),
        None,
    ] {
        let ctx = egui::Context::default();
        let (mut panel, _) = super::details_chat::selected(PeerState::Online);
        interrupted(&ctx, &mut panel, ENDPOINT, |panel| match view {
            Some(view) => accept_view(panel, view),
            None => panel.invalidate(),
        });
        assert!(panel.selected.is_none());
        let fresh = snapshot(&[PeerState::Online]);
        accept_view(&mut panel, DeviceView::Snapshot(fresh));
        let output = idle(&ctx, &mut panel);
        assert!(label_pos(&output, IP).is_none());
        assert!(label_pos(&output, ENDPOINT).is_none());
    }
}

#[test]
fn narrow_details_wrap_actions_above_long_fields() {
    let ctx = egui::Context::default();
    let mut panel = DevicesPanel::default();
    let mut row = snapshot(&[PeerState::Online]).rows()[0].clone();
    row.key.sender_name = vec![b'n'; 32];
    row.key.sender_host = vec![b'h'; 32];
    let key = row.key.clone();
    let fresh = snapshot_rows(vec![row]);
    accept_view(&mut panel, DeviceView::Snapshot(fresh));
    panel.selected = Some(key);
    let narrow = |panel: &mut DevicesPanel, events| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(240.0, 520.0),
            )),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| panel.draw_details(ctx))
    };
    for _ in 0..4 {
        narrow(&mut panel, vec![]);
    }
    let output = narrow(&mut panel, vec![]);
    let first = label_pos(&output, "Open conversation").unwrap();
    let last = label_pos(&output, ENDPOINT).unwrap();
    assert!(last.y > first.y);
    let mut copies = 0;
    click(&output, ENDPOINT, |events| {
        let output = narrow(&mut panel, events);
        for command in output.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = command {
                assert_eq!(text, "192.0.2.1:2425");
                copies += 1;
            }
        }
    });
    assert_eq!(copies, 1);
}
