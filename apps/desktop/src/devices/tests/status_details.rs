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
