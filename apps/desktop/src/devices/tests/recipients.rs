use super::*;
use crate::inbox::tests::click;

fn frame(
    ctx: &egui::Context,
    panel: &mut DevicesPanel,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let input = egui::RawInput {
        events,
        ..Default::default()
    };
    ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.set_width(180.0);
            panel.sidebar(ui, 320.0);
        });
    })
}

fn check_collision(interface: bool) {
    let ctx = egui::Context::default();
    let mut panel = DevicesPanel::default();
    let mut first = snapshot(&[PeerState::Online]).rows()[0].clone();
    first.key.sender_name = b"demo".to_vec();
    first.key.sender_host = b"desk\xff".to_vec();
    let mut second = first.clone();
    if interface {
        second.key.interface_scope += 1;
    } else {
        second.key.sender_host = b"other".to_vec();
    }
    let rows = vec![first.clone(), second.clone()];
    accept_view(
        &mut panel,
        DeviceView::Snapshot(snapshot_rows(rows.clone())),
    );
    for (row, body) in [(&first, "one"), (&second, "two")] {
        panel.conversation = Some(row.key.clone());
        panel.draft.bind(&ctx, Some(&row.key));
        assert!(panel.draft.stage_retry(&ctx, &row.key, body));
    }
    accept_view(&mut panel, DeviceView::Failed(ErrorCode::ResourceLimit));
    assert_eq!(panel.threads().count(), 0);
    panel.list.query = "hidden".into();
    accept_view(&mut panel, DeviceView::Snapshot(snapshot_rows(rows)));
    assert!(panel.list.indices().is_empty());
    assert!(panel.conversation.is_none());
    panel.conversation = Some(second.key.clone());
    panel.draft.bind(&ctx, Some(&second.key));
    let output = frame(&ctx, &mut panel, vec![]);
    let label = |row: &SnapshotRow| {
        format!(
            "[Draft] demo\n{}\nscope {} · {}",
            row.key.endpoint,
            row.key.interface_scope,
            row.display_host()
        )
    };
    assert_ne!(label(&first), label(&second));
    for row in [&first, &second] {
        let expected = label(row);
        assert!(output.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(t) => t.galley.text() == expected && !t.galley.elided,
            _ => false,
        }));
    }
    click(&output, &label(&first), |events| {
        frame(&ctx, &mut panel, events);
    });
    assert_eq!(panel.conversation.as_ref(), Some(&first.key));
    assert_eq!(panel.draft.text_for(&first.key), Some("one"));
    assert!(panel.draft.retrying());
    assert!(panel.draft.has_text(&second.key));
}

#[test]
fn shared_endpoint_shows_escaped_host_before_restoring_retry() {
    check_collision(false);
}

#[test]
fn shared_endpoint_shows_interface_before_restoring_retry() {
    check_collision(true);
}
