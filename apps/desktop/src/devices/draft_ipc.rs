//! Only for the E4b controller after private namespace checks.
use super::*;
use lanlink_core::ipc::users_snapshot::{UsersRead, UsersReader};
use lanlink_core::ipc::{self, encode_request};
use lanlink_ipc::linux;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;

fn refresh(panel: &mut DevicesPanel) {
    let deadline = Instant::now() + Duration::from_secs(5);
    assert!(panel.refresh());
    assert!(panel.list.indices().is_empty());
    assert!(panel.selected_row().is_none());
    assert!(panel.conversation_row().is_none());
    while panel.busy() {
        assert!(Instant::now() < deadline, "desktop refresh timeout");
        panel.poll();
        thread::sleep(Duration::from_millis(1));
    }
    assert!(!panel.reading.log_failed);
}

fn complete(panel: &mut DevicesPanel, expected: &[PeerKey]) -> u64 {
    refresh(panel);
    let DeviceView::Snapshot(snapshot) = &panel.reading.view else {
        panic!("missing fresh snapshot");
    };
    assert_eq!(snapshot.total(), expected.len());
    for (row, key) in snapshot.rows().iter().zip(expected) {
        assert_eq!(&row.key, key);
    }
    snapshot.id()
}

fn compete(panel: &mut DevicesPanel) -> u64 {
    let uid = linux::effective_uid();
    let dir = linux::runtime_path(uid).unwrap();
    linux::private_dir(&dir, uid).unwrap();
    let path = dir.join("v1.sock");
    let meta = linux::socket_metadata(&path, uid).unwrap();
    assert_eq!(meta.permissions().mode() & 0o7777, 0o600);
    let mut stream = linux::probe_connect(&path).unwrap();
    linux::verify_peer(&stream, uid).unwrap();
    stream.set_nonblocking(false).unwrap();
    let deadline = Instant::now() + ipc::FRAME_BUDGET;
    let mut transfer = |buf: &mut [u8], write: bool, end: Instant| {
        let left = Some(end.saturating_duration_since(Instant::now()));
        if write {
            stream.set_write_timeout(left)?;
            stream.write(buf)
        } else {
            stream.set_read_timeout(left)?;
            stream.read(buf)
        }
    };
    let id = "draft-holder";
    let request = encode_request(id, "users").unwrap();
    ipc::write_frame(&mut transfer, &request, deadline).unwrap();
    let mut reader = UsersReader::new(id).unwrap();
    for page in 0..=8 {
        let frame = ipc::read_frame(&mut transfer, deadline).unwrap();
        match reader.push(&frame).unwrap() {
            UsersRead::Pending if page < 8 => {
                if page == 0 {
                    // First actual page, before the remaining daemon ticks.
                    refresh(panel);
                    let busy = DeviceView::Failed(ErrorCode::ResourceLimit);
                    assert_eq!(panel.reading.view, busy);
                }
            }
            UsersRead::Snapshot(snapshot) if page == 8 => {
                assert_eq!(snapshot.total(), 256);
                return snapshot.id();
            }
            _ => panic!("unexpected holder response"),
        }
    }
    panic!("incomplete holder snapshot");
}

fn enter(draft: &mut Draft, ctx: &egui::Context) {
    let editor = egui::Id::new("conversation-draft");
    let frame = |draft: &mut Draft, events| {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(!draft.draw(ui), "implicit submission");
            });
        });
    };
    frame(draft, vec![]);
    ctx.memory_mut(|m| m.request_focus(editor));
    let key = |pressed| egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    frame(draft, vec![key(true), key(false)]);
    assert!(ctx.memory(|m| m.has_focus(editor)));
}

const BODIES: [&str; 2] = ["g06-private-one", "g06-private-two"];

pub(crate) fn stage(panel: &mut DevicesPanel, expected: &[PeerKey]) {
    let ctx = egui::Context::default();
    assert_eq!(expected.len(), 256);
    for (key, body) in expected[..2].iter().zip(BODIES) {
        assert!(panel.native_select(key));
        panel.draft.bind(&ctx, Some(key));
        assert!(panel.draft.stage_retry(&ctx, key, body));
    }
}

pub(crate) fn verify(panel: &mut DevicesPanel, expected: &[PeerKey]) -> u64 {
    let ctx = egui::Context::default();
    let previous = complete(panel, expected);
    let keys = [&expected[0], &expected[1]];
    // Reopen the original drafts after the CLI rounds. Never re-stage them.
    for (key, body) in keys.into_iter().zip(BODIES) {
        assert!(panel.native_select(key));
        panel.draft.bind(&ctx, Some(key));
        assert!(panel.draft.text_for(key) == Some(body));
        assert!(panel.draft.retrying());
    }
    let popup = egui::Id::new("draft-menu");
    panel.selected = Some(keys[0].clone());
    panel.menu.open_for(keys[0], popup, &ctx);
    egui::Popup::open_id(&ctx, popup);
    for offset in 1..=2 {
        assert_eq!(compete(panel), previous + offset);
        panel.menu.begin_draw(&ctx);
        assert!(panel.menu.target.is_none());
        assert!(!egui::Popup::is_id_open(&ctx, popup));
        assert!(panel.selected.is_none());
        assert!(panel.conversation.is_none());
        assert!(panel.list.indices().is_empty());
        for key in keys {
            assert!(!panel.native_select(key));
            assert!(panel.draft.has_text(key));
            assert!(panel.draft.text_for(key).is_none());
        }
    }
    let fresh = complete(panel, expected);
    assert_eq!(fresh, previous + 3);
    assert!(panel.conversation.is_none());
    for (key, body) in keys.into_iter().zip(BODIES) {
        assert!(panel.draft.text_for(key).is_none());
        assert!(panel.native_select(key));
        panel.draft.bind(&ctx, Some(key));
        assert!(panel.draft.text_for(key) == Some(body));
        assert!(panel.draft.retrying());
        enter(&mut panel.draft, &ctx);
        assert!(panel.draft.retrying());
        assert!(panel.draft.text_for(key) == Some(body));
    }
    panel.invalidate();
    for key in keys {
        assert!(!panel.draft.has_text(key));
    }
    fresh
}
