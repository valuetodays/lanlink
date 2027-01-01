use super::*;
use crate::Desktop;
use crate::inbox::tests::{click, receive_for_sidebar};
use crate::live_devices::LiveDevices;

struct Window {
    app: Desktop,
    ctx: egui::Context,
    key: PeerKey,
}

impl Window {
    fn new() -> Self {
        let mut devices = LiveDevices::settings_fixture();
        let panel = devices.native_panel();
        let DeviceView::Snapshot(snapshot) = &panel.reading.view else {
            panic!("expected an online peer");
        };
        let key = snapshot.rows()[0].key.clone();
        panel.conversation = Some(key.clone());
        let app = Desktop {
            preferences: crate::preferences::Session::open(None),
            shell: crate::shell::Shell::launch(true).unwrap().unwrap(),
            panel: crate::StatusPanel::default(),
            devices,
            status_dialog: Default::default(),
            exit_dialog: Default::default(),
            smoke: None,
            frames: 0,
        };
        let ctx = egui::Context::default();
        // Place the chat away from the main window's status button.
        let _ = ctx.run(Self::input(true, vec![]), |ctx| {
            egui::Window::new("Conversation")
                .id(egui::Id::new("device_conversation"))
                .current_pos(egui::pos2(360.0, 60.0))
                .show(ctx, |_| {});
        });
        let mut window = Self { app, ctx, key };
        for _ in 0..4 {
            window.frame(true, vec![]);
        }
        window
    }

    fn input(focused: bool, events: Vec<egui::Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 1024.0),
            )),
            focused,
            events,
            ..Default::default()
        }
    }

    fn frame(&mut self, focused: bool, events: Vec<egui::Event>) -> egui::FullOutput {
        self.ctx.run(Self::input(focused, events), |ctx| {
            self.app.draw(ctx);
        })
    }

    fn receive(&mut self, number: u32) {
        let panel = self.app.devices.native_panel();
        receive_for_sidebar(&mut panel.inbox, &self.key, number);
    }

    fn unread(&mut self) -> usize {
        self.app.devices.native_panel().inbox.unread(&self.key)
    }

    fn edit(&mut self) {
        self.ctx
            .memory_mut(|m| m.request_focus(egui::Id::new("conversation-draft")));
        self.frame(true, vec![egui::Event::Paste("sample".into())]);
        let draft = &self.app.devices.native_panel().draft;
        assert_eq!(draft.text_for(&self.key), Some("sample"));
    }

    fn press(&mut self, key: egui::Key) {
        let event = egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(true, vec![event]);
    }
}

#[test]
fn status_button_release_and_following_frame_protect_unread() {
    let mut window = Window::new();
    window.receive(1);
    let output = window.frame(true, vec![]);
    assert_eq!(window.unread(), 0);
    let mut releasing = false;
    click(&output, "Status details", |events| {
        if releasing {
            window.receive(2);
        }
        window.frame(true, events);
        releasing = true;
    });
    assert!(window.app.status_dialog.is_open());
    let opening = window.unread();
    window.receive(3);
    window.frame(true, vec![]);
    assert!(window.app.status_dialog.is_open());
    assert_eq!((opening, window.unread()), (1, 2));
}

#[test]
fn status_open_with_editor_focus_blocks_enter_intent() {
    let mut control = Window::new();
    control.edit();
    control.press(egui::Key::Enter);
    assert_eq!(control.app.devices.native_panel().inbox.enter_intents, 1);

    let mut window = Window::new();
    window.edit();
    window.app.status_dialog.open();
    window.press(egui::Key::Enter);
    assert!(window.app.status_dialog.is_open());
    assert_eq!(window.app.devices.native_panel().inbox.enter_intents, 0);
}

#[test]
fn status_open_with_editor_focus_blocks_paste() {
    let mut window = Window::new();
    window.edit();
    window.app.status_dialog.open();
    window.frame(true, vec![egui::Event::Paste("ignored".into())]);
    assert!(window.app.status_dialog.is_open());
    let draft = &window.app.devices.native_panel().draft;
    assert_eq!(draft.text_for(&window.key), Some("sample"));
}

impl Window {
    fn settle(&mut self) -> egui::FullOutput {
        for _ in 0..2 {
            self.frame(true, vec![]);
        }
        self.frame(true, vec![])
    }

    fn click(&mut self, label: &str) {
        let output = self.settle();
        click(&output, label, |events| {
            self.frame(true, events);
        });
    }

    fn attention(&mut self, focused: bool) -> Vec<egui::UserAttentionType> {
        let output = self.frame(focused, vec![]);
        output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .filter_map(|command| match command {
                egui::ViewportCommand::RequestUserAttention(kind) => Some(*kind),
                egui::ViewportCommand::Focus => panic!("unexpected focus"),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn ok_preserves_draft_and_only_visible_chat_can_mark_read() {
    let mut window = Window::new();
    window.edit();
    window.click("Status details");
    assert!(window.app.status_dialog.is_open());
    window.receive(1);
    window.click("OK");
    assert!(!window.app.status_dialog.is_open());
    assert_eq!(window.unread(), 1);
    window.frame(false, vec![]);
    assert_eq!(window.unread(), 1);
    window.settle();
    assert_eq!(window.unread(), 0);
    window.press(egui::Key::Enter);
    let panel = window.app.devices.native_panel();
    assert_eq!(panel.inbox.enter_intents, 0);
    assert_eq!(panel.conversation.as_ref(), Some(&window.key));
    assert_eq!(panel.draft.text_for(&window.key), Some("sample"));
}

#[test]
fn escape_keeps_retry_confirmation_and_does_not_replay_attention() {
    use egui::UserAttentionType::{Informational, Reset};

    let mut window = Window::new();
    *window.app.devices.message_alerts() = true;
    let draft = &mut window.app.devices.native_panel().draft;
    assert!(draft.stage_retry(&window.ctx, &window.key, "retry"));
    window.click("Status details");
    window.receive(1);
    assert_eq!(window.attention(false), [Informational]);
    window.receive(2);
    assert!(window.attention(false).is_empty());
    assert_eq!(window.attention(true), [Reset]);
    assert!(window.app.status_dialog.is_open());
    window.press(egui::Key::Escape);
    assert!(!window.app.status_dialog.is_open());
    assert_eq!(window.unread(), 2);
    assert!(window.attention(false).is_empty());
    window.settle();
    assert_eq!(window.unread(), 0);
    window
        .ctx
        .memory_mut(|m| m.request_focus(egui::Id::new("conversation-draft")));
    window.press(egui::Key::Enter);
    let panel = window.app.devices.native_panel();
    assert_eq!(panel.inbox.enter_intents, 0);
    assert!(panel.draft.retrying());
    assert_eq!(panel.draft.text_for(&window.key), Some("retry"));
}

#[test]
fn subscription_reset_clears_chat_while_status_is_open() {
    let mut window = Window::new();
    window.edit();
    window.click("Status details");
    window.receive(1);
    window.frame(true, vec![]);
    assert_eq!(window.unread(), 1);
    let panel = window.app.devices.native_panel();
    assert!(panel.draft.has_text(&window.key));
    panel.inbox.reset();
    window.frame(true, vec![]);
    assert!(window.app.status_dialog.is_open());
    assert_eq!(window.unread(), 0);
    let panel = window.app.devices.native_panel();
    assert!(!panel.draft.has_text(&window.key));
    window.click("OK");
    window.settle();
    let draft = &window.app.devices.native_panel().draft;
    assert_eq!(draft.text_for(&window.key), Some(""));
}

#[test]
fn exit_replaces_status_without_exposing_chat_or_restoring_the_old_modal() {
    let mut window = Window::new();
    window.click("Status details");
    assert!(window.app.status_dialog.is_open());
    window.receive(1);
    window.app.exit_dialog.request();
    window.frame(true, vec![]);
    assert!(window.app.exit_dialog.pending());
    assert!(!window.app.status_dialog.is_open());
    assert_eq!(window.unread(), 1);
    window.click("Cancel");
    assert!(!window.app.exit_dialog.pending());
    assert!(!window.app.status_dialog.is_open());
    assert_eq!(window.unread(), 1);
    window.settle();
    assert_eq!(window.unread(), 0);
}

#[test]
fn backdrop_click_dismisses_status_without_reading_the_chat_underneath() {
    let mut window = Window::new();
    window.click("Status details");
    window.settle();
    assert!(window.app.status_dialog.is_open());
    window.receive(1);
    let pos = egui::pos2(1200.0, 900.0);
    for pressed in [true, false] {
        let button = egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        window.frame(true, vec![egui::Event::PointerMoved(pos), button]);
    }
    assert!(!window.app.status_dialog.is_open());
    assert_eq!(window.unread(), 1);
    window.settle();
    assert_eq!(window.unread(), 0);
}

#[test]
fn modal_opening_on_release_blocks_details_copy_until_a_new_click() {
    for exit in [false, true] {
        let mut window = Window::new();
        window.edit();
        window.app.devices.native_panel().selected = Some(window.key.clone());
        let output = window.settle();
        let mut releasing = false;
        click(&output, "Copy IP address", |events| {
            if releasing {
                if exit {
                    window.app.exit_dialog.request();
                } else {
                    window.app.status_dialog.open();
                }
            }
            let frame = window.frame(true, events);
            assert!(frame.platform_output.commands.is_empty());
            releasing = true;
        });
        let blocked = window.settle();
        assert!(blocked.platform_output.commands.is_empty());
        assert_eq!(window.app.exit_dialog.pending(), exit);
        assert_eq!(window.app.status_dialog.is_open(), !exit);
        window.press(egui::Key::Escape);
        let output = window.settle();
        assert!(output.platform_output.commands.is_empty());
        let mut copies = 0;
        click(&output, "Copy IP address", |events| {
            let frame = window.frame(true, events);
            copies += frame.platform_output.commands.len();
        });
        assert_eq!(copies, 1);
        let panel = window.app.devices.native_panel();
        assert_eq!(panel.conversation.as_ref(), Some(&window.key));
        assert_eq!(panel.selected.as_ref(), Some(&window.key));
        assert_eq!(panel.draft.text_for(&window.key), Some("sample"));
    }
}
