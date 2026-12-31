use super::*;
use crate::inbox::tests::{click, key, receive_for_sidebar};
use crate::live_devices::LiveDevices;
use egui::UserAttentionType::{Informational, Reset};

struct Window {
    session: Session,
    live: LiveDevices,
    ctx: egui::Context,
    _root: Sandbox,
}

impl Window {
    fn new(enabled: bool) -> Self {
        let root = Sandbox::new();
        let session = Session::open(Some(&root.0));
        let mut live = LiveDevices::settings_fixture();
        *live.message_alerts() = enabled;
        Self {
            session,
            live,
            ctx: egui::Context::default(),
            _root: root,
        }
    }

    fn open(&mut self) {
        self.session.edit(*self.live.message_alerts());
        assert!(self.session.editing());
    }

    fn receive(&mut self, number: u32) {
        receive_for_sidebar(&mut self.live.native_panel().inbox, &key(), number);
    }

    fn frame(&mut self, focused: bool, events: Vec<egui::Event>) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(680.0, 540.0),
            )),
            focused,
            events,
            ..Default::default()
        };
        self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                if self.session.editing() {
                    ui.disable();
                }
                crate::draw_workspace(ui, &mut self.session, &mut self.live);
            });
            if self.session.editing() {
                self.session.dialog(ctx, self.live.discovery_status());
            } else {
                self.live.draw_toast(ctx);
            }
        })
    }

    fn requests(&mut self, focused: bool) -> Vec<egui::UserAttentionType> {
        attention(&self.frame(focused, vec![]))
    }

    fn press(&mut self, label: &str) {
        for _ in 0..2 {
            assert!(self.requests(true).is_empty());
        }
        let output = self.frame(true, vec![]);
        assert!(attention(&output).is_empty());
        click(&output, label, |events| {
            assert!(attention(&self.frame(true, events)).is_empty());
        });
    }
}

fn attention(output: &egui::FullOutput) -> Vec<egui::UserAttentionType> {
    let mut requests = Vec::new();
    for view in output.viewport_output.values() {
        for command in &view.commands {
            match command {
                egui::ViewportCommand::RequestUserAttention(kind) => requests.push(*kind),
                egui::ViewportCommand::Focus => panic!("unexpected focus request"),
                _ => {}
            }
        }
    }
    requests
}

#[test]
fn settings_background_receipt_requests_once_and_rearms_after_focus() {
    let mut window = Window::new(true);
    window.open();
    window.receive(1);
    assert_eq!(window.requests(false), [Informational]);
    window.receive(2);
    assert!(window.requests(false).is_empty());
    assert_eq!(window.requests(true), [Reset]);
    assert!(window.requests(false).is_empty());
    window.receive(3);
    assert_eq!(window.requests(false), [Informational]);
    assert_eq!(window.live.native_panel().inbox.unread(&key()), 3);
}

#[test]
fn settings_focus_resets_an_existing_background_request() {
    let mut window = Window::new(true);
    window.receive(1);
    assert_eq!(window.requests(false), [Informational]);
    window.open();
    assert_eq!(window.requests(true), [Reset]);
    assert!(window.requests(true).is_empty());
    assert_eq!(window.live.native_panel().inbox.unread(&key()), 1);
}

#[test]
fn settings_cancel_does_not_replay_a_foreground_receipt_after_focus_loss() {
    let mut window = Window::new(true);
    window.open();
    window.receive(1);
    assert!(window.requests(true).is_empty());
    window.press("Cancel");
    assert!(!window.session.editing());
    assert!(window.requests(false).is_empty());
    assert_eq!(window.live.native_panel().inbox.unread(&key()), 1);
}

#[test]
fn settings_subscription_end_with_modal_open_resets_attention_once() {
    let mut window = Window::new(true);
    window.open();
    window.receive(1);
    assert_eq!(window.requests(false), [Informational]);
    window.live.native_panel().inbox.reset();
    assert_eq!(window.requests(false), [Reset]);
    assert!(window.requests(false).is_empty());
    assert_eq!(window.live.native_panel().inbox.unread(&key()), 0);
    assert!(window.session.editing());
}

#[test]
fn settings_save_enables_only_future_receipts() {
    let mut window = Window::new(false);
    window.open();
    window.press("Notifications");
    window.press("Show new message alerts");
    assert!(!*window.live.message_alerts());
    window.receive(1);
    assert!(window.requests(false).is_empty());
    window.press("Save settings");
    let deadline = Instant::now() + Duration::from_secs(5);
    while window.session.work.is_some() {
        assert!(Instant::now() < deadline);
        assert!(window.requests(false).is_empty());
        thread::yield_now();
    }
    assert!(window.session.saved && !window.session.editing());
    assert!(*window.live.message_alerts());
    assert!(window.requests(false).is_empty());
    window.receive(2);
    assert_eq!(window.requests(false), [Informational]);
    assert_eq!(window.live.native_panel().inbox.unread(&key()), 2);
}

#[test]
fn settings_unsaved_disable_keeps_runtime_alerts_without_a_modal_preview() {
    let mut window = Window::new(true);
    window.open();
    window.press("Notifications");
    window.press("Show new message alerts");
    assert!(*window.live.message_alerts());
    window.receive(1);
    let output = window.frame(false, vec![]);
    assert_eq!(attention(&output), [Informational]);
    for shape in &output.shapes {
        if let egui::Shape::Text(text) = &shape.shape {
            assert_ne!(text.galley.text(), "New message");
            assert!(!text.galley.text().contains("fixture-1"));
        }
    }
    assert_eq!(window.requests(true), [Reset]);
    window.press("Cancel");
    assert!(*window.live.message_alerts());
    assert!(window.requests(false).is_empty());
    window.receive(2);
    assert_eq!(window.requests(false), [Informational]);
}
