use super::*;
use crate::dialogs::ExitDialog;
use crate::inbox::tests::receive_for_sidebar;
use crate::live_devices::LiveDevices;
use crate::preferences::Session;

struct Window {
    ctx: egui::Context,
    live: LiveDevices,
    prefs: Session,
    exit: ExitDialog,
    key: PeerKey,
    minimized: bool,
}

impl Window {
    fn new() -> Self {
        let mut live = LiveDevices::settings_fixture();
        let panel = live.native_panel();
        let DeviceView::Snapshot(snapshot) = &panel.reading.view else {
            panic!("expected a complete snapshot");
        };
        let key = snapshot.rows()[0].key.clone();
        panel.conversation = Some(key.clone());
        let mut window = Self {
            ctx: egui::Context::default(),
            live,
            prefs: Session::open(None),
            exit: ExitDialog::default(),
            key,
            minimized: false,
        };
        for _ in 0..4 {
            window.frame(false, true, vec![]);
        }
        window
    }

    fn receive(&mut self, number: u32) {
        receive_for_sidebar(&mut self.live.native_panel().inbox, &self.key, number);
    }

    fn unread(&mut self) -> usize {
        self.live.native_panel().inbox.unread(&self.key)
    }

    fn frame(&mut self, close: bool, focused: bool, events: Vec<egui::Event>) -> egui::FullOutput {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 1000.0),
            )),
            focused,
            events,
            ..Default::default()
        };
        let view = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
        view.minimized = Some(self.minimized);
        if close {
            view.events.push(egui::ViewportEvent::Close);
        }
        self.ctx.run(input, |ctx| {
            self.exit.intercept_close(ctx);
            egui::CentralPanel::default().show(ctx, |ui| {
                if self.exit.pending() {
                    ui.disable();
                }
                crate::draw_workspace(ui, &mut self.prefs, &mut self.live);
            });
            self.exit.draw(ctx);
        })
    }

    fn edit(&mut self) {
        self.ctx
            .memory_mut(|m| m.request_focus(egui::Id::new("conversation-draft")));
        self.frame(false, true, vec![egui::Event::Paste("sample".into())]);
        let draft = &self.live.native_panel().draft;
        assert_eq!(draft.text_for(&self.key), Some("sample"));
    }

    fn enter(&mut self, close: bool) -> usize {
        let key = egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(close, true, vec![key]);
        self.live.native_panel().inbox.enter_intents
    }
}

#[test]
fn exit_opening_and_pending_protect_unread() {
    let mut window = Window::new();
    window.receive(1);
    window.frame(false, true, vec![]);
    assert_eq!(window.unread(), 0);
    window.receive(2);
    window.frame(true, true, vec![]);
    assert!(window.exit.pending());
    let opening = window.unread();
    window.receive(3);
    window.frame(false, true, vec![]);
    assert_eq!((opening, window.unread()), (1, 2));
}

#[test]
fn exit_opening_blocks_an_otherwise_valid_editor_enter() {
    let mut control = Window::new();
    control.edit();
    assert_eq!(control.enter(false), 1);

    let mut window = Window::new();
    window.edit();
    let intents = window.enter(true);
    assert!(window.exit.pending());
    assert_eq!(intents, 0);
}

#[test]
fn minimized_with_lagging_focus_keeps_unread_until_visible() {
    let mut window = Window::new();
    window.minimized = true;
    window.receive(1);
    window.frame(false, true, vec![]);
    assert_eq!(window.unread(), 1);
    window.minimized = false;
    window.frame(false, false, vec![]);
    assert_eq!(window.unread(), 1);
    for _ in 0..3 {
        window.frame(false, true, vec![]);
    }
    assert_eq!(window.unread(), 0);
}

impl Window {
    fn release_enter(&mut self) {
        let release = egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(false, true, vec![release]);
    }

    fn choose(&mut self, label: &str) -> bool {
        assert!(self.exit.pending());
        for _ in 0..2 {
            self.frame(false, true, vec![]);
        }
        let output = self.frame(false, true, vec![]);
        let mut minimized = false;
        crate::inbox::tests::click(&output, label, |events| {
            let output = self.frame(false, true, events);
            for command in &output.viewport_output[&egui::ViewportId::ROOT].commands {
                match command {
                    egui::ViewportCommand::Minimized(true) => minimized = true,
                    egui::ViewportCommand::Close => panic!("unexpected close"),
                    _ => {}
                }
            }
        });
        assert!(!self.exit.pending());
        minimized
    }

    fn attention(&mut self, focused: bool) -> Vec<egui::UserAttentionType> {
        let output = self.frame(false, focused, vec![]);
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
fn exit_cancel_preserves_draft_and_requires_fresh_editor_focus() {
    let mut window = Window::new();
    window.edit();
    window.receive(1);
    window.frame(true, true, vec![egui::Event::Paste("ignored".into())]);
    assert_eq!(window.enter(false), 0);
    window.release_enter();
    assert!(window.exit.pending());
    assert!(!window.choose("Cancel"));
    assert_eq!(window.unread(), 1);
    for _ in 0..3 {
        window.frame(false, true, vec![]);
    }
    assert_eq!(window.unread(), 0);
    assert_eq!(window.enter(false), 0);
    window.release_enter();
    let panel = window.live.native_panel();
    assert_eq!(panel.conversation.as_ref(), Some(&window.key));
    assert_eq!(panel.draft.text_for(&window.key), Some("sample"));
    window
        .ctx
        .memory_mut(|m| m.request_focus(egui::Id::new("conversation-draft")));
    window.frame(false, true, vec![egui::Event::Paste("x".into())]);
    let draft = &window.live.native_panel().draft;
    assert_eq!(draft.text_for(&window.key).unwrap().len(), 7);
    assert_eq!(window.enter(false), 1);
}

#[test]
fn exit_minimize_preserves_retry_and_coalesces_attention_until_restore() {
    use egui::UserAttentionType::{Informational, Reset};

    let mut window = Window::new();
    *window.live.message_alerts() = true;
    let draft = &mut window.live.native_panel().draft;
    assert!(draft.stage_retry(&window.ctx, &window.key, "retry"));
    window.frame(true, true, vec![]);
    assert!(window.choose("Minimize"));
    window.minimized = true;
    window.receive(1);
    // The OS may still report focus on the first minimized frame.
    assert_eq!(window.attention(true), [Informational]);
    window.receive(2);
    assert!(window.attention(false).is_empty());
    assert_eq!(window.unread(), 2);
    window.minimized = false;
    assert_eq!(window.attention(true), [Reset]);
    for _ in 0..3 {
        assert!(window.attention(true).is_empty());
    }
    assert_eq!(window.unread(), 0);
    window
        .ctx
        .memory_mut(|m| m.request_focus(egui::Id::new("conversation-draft")));
    assert_eq!(window.enter(false), 0);
    window.release_enter();
    let draft = &window.live.native_panel().draft;
    assert!(draft.retrying());
    assert_eq!(draft.text_for(&window.key), Some("retry"));
}

#[test]
fn exit_pending_still_clears_drafts_on_subscription_end() {
    let mut window = Window::new();
    window.edit();
    window.receive(1);
    window.frame(true, true, vec![]);
    let panel = window.live.native_panel();
    assert!(panel.draft.has_text(&window.key));
    panel.inbox.reset();
    window.frame(false, true, vec![]);
    assert!(window.exit.pending());
    assert_eq!(window.unread(), 0);
    assert!(!window.live.native_panel().draft.has_text(&window.key));
    assert!(!window.choose("Cancel"));
    for _ in 0..3 {
        window.frame(false, true, vec![]);
    }
    let draft = &window.live.native_panel().draft;
    assert_eq!(draft.text_for(&window.key), Some(""));
}
