use super::*;
use crate::draft::Draft;
use lanlink_core::peer_table::PeerKey;

struct Editor {
    ctx: egui::Context,
    draft: Draft,
    peer: PeerKey,
}

impl Editor {
    fn new() -> Self {
        let mut editor = Self {
            ctx: egui::Context::default(),
            draft: Draft::default(),
            peer: PeerKey {
                interface_scope: 1,
                endpoint: "192.0.2.2:2425".parse().unwrap(),
                sender_name: b"fixture".to_vec(),
                sender_host: b"host".to_vec(),
            },
        };
        editor.frame(vec![]);
        editor.ctx.memory_mut(|m| m.request_focus(editor_id()));
        editor.frame(vec![Event::Paste("原文".into())]);
        editor
    }

    fn frame(&mut self, events: Vec<Event>) -> bool {
        self.draft.bind(&self.ctx, Some(&self.peer));
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let mut send = false;
        let _ = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                send |= self.draft.draw(ui);
            });
        });
        send
    }

    fn ready(&self) -> Option<&str> {
        self.draft.text_for(&self.peer)
    }
}

fn enter(modifiers: Modifiers, pressed: bool) -> Event {
    Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

fn tap(modifiers: Modifiers) -> Vec<Event> {
    vec![enter(modifiers, true), enter(modifiers, false)]
}

fn preedit() -> Vec<Event> {
    vec![
        Event::Ime(ImeEvent::Enabled),
        Event::Ime(ImeEvent::Preedit("zhong".into())),
    ]
}

#[test]
fn shift_newline_and_single_plain_enter_without_repeat() {
    let mut editor = Editor::new();
    assert!(!editor.frame(tap(Modifiers::SHIFT)));
    assert!(editor.ready() == Some("原文\n"));
    for other in [Modifiers::CTRL, Modifiers::ALT, Modifiers::COMMAND] {
        assert!(!editor.frame(tap(other)));
    }
    assert!(editor.frame(vec![enter(Modifiers::NONE, true)]));
    assert!(!editor.frame(vec![enter(Modifiers::NONE, true)]));
    assert!(!editor.frame(vec![enter(Modifiers::NONE, false)]));
    assert!(editor.ready() == Some("原文\n"));
}

#[test]
fn preedit_and_confirmation_never_trigger_send_in_either_event_order() {
    for key_first in [true, false] {
        let mut editor = Editor::new();
        assert!(!editor.frame(preedit()));
        assert!(!editor.frame(tap(Modifiers::SHIFT)));
        assert!(!editor.frame(tap(Modifiers::NONE)));
        assert!(editor.ready().is_none());
        assert!(editor.draft.body.text == "原文");
        let mut events = tap(Modifiers::NONE);
        let index = usize::from(key_first) * events.len();
        events.insert(index, Event::Ime(ImeEvent::Commit("中".into())));
        events.push(Event::Ime(ImeEvent::Disabled));
        assert!(!editor.frame(events));
        assert!(editor.ready().is_none());
        assert!(editor.frame(tap(Modifiers::NONE)));
        assert!(editor.ready() == Some("原文中"));
    }
}

#[test]
fn cancellation_preserves_selection_and_commit_replaces_it_once() {
    let mut editor = Editor::new();
    editor.frame(vec![Event::Key {
        key: Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    }]);
    editor.frame(preedit());
    editor.frame(vec![Event::Ime(ImeEvent::Disabled)]);
    editor.frame(vec![]);
    assert!(editor.ready() == Some("原文"));
    editor.frame(preedit());
    editor.frame(vec![Event::Ime(ImeEvent::Commit("中文".into()))]);
    editor.frame(vec![]);
    assert!(editor.ready() == Some("中文"));
}

#[test]
fn over_limit_commit_cannot_send_previous_text() {
    let mut editor = Editor::new();
    editor.frame(preedit());
    let too_long = "字".repeat(MAX_DATAGRAM_BYTES / 3 + 1);
    let mut events = tap(Modifiers::NONE);
    events.push(Event::Ime(ImeEvent::Commit(too_long)));
    assert!(!editor.frame(events));
    editor.frame(vec![]);
    assert!(editor.draft.body.text == "原文");
    assert!(editor.ready().is_none());
}

#[test]
fn focus_loss_and_recipient_switch_clear_preedit_without_sending() {
    let mut editor = Editor::new();
    editor.frame(preedit());
    editor.ctx.memory_mut(|m| m.surrender_focus(editor_id()));
    assert!(!editor.frame(tap(Modifiers::NONE)));
    assert!(editor.draft.input.preedit.is_none());
    editor.ctx.memory_mut(|m| m.request_focus(editor_id()));
    editor.frame(preedit());
    editor.peer.sender_host.push(b'x');
    assert!(!editor.frame(tap(Modifiers::NONE)));
    assert!(editor.draft.input.preedit.is_none());
    assert!(editor.ready() == Some(""));
}

#[test]
fn retry_never_accepts_plain_enter_as_confirmation() {
    let mut editor = Editor::new();
    editor.draft.submitted(&editor.ctx);
    assert!(editor.draft.stage_retry(&editor.ctx, &editor.peer, "again"));
    editor.frame(vec![]);
    editor.ctx.memory_mut(|m| m.request_focus(editor_id()));
    assert!(!editor.frame(tap(Modifiers::NONE)));
    assert!(editor.draft.retrying());
    assert!(editor.ready() == Some("again"));
}

fn shortcut(key: Key, modifiers: Modifiers) -> Vec<Event> {
    [true, false]
        .into_iter()
        .map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        })
        .collect()
}

fn emptied_retry() -> Editor {
    let mut editor = Editor::new();
    editor.draft.submitted(&editor.ctx);
    assert!(editor.draft.stage_retry(&editor.ctx, &editor.peer, "again"));
    editor.frame(vec![]);
    editor.ctx.memory_mut(|m| m.request_focus(editor_id()));
    assert!(!editor.frame(shortcut(Key::A, Modifiers::COMMAND)));
    assert!(!editor.frame(shortcut(Key::Backspace, Modifiers::NONE)));
    assert!(editor.ready() == Some(""));
    editor
}

#[test]
fn retry_undo_after_deletion_still_requires_confirmation() {
    let mut editor = emptied_retry();
    assert!(!editor.frame(shortcut(Key::Z, Modifiers::COMMAND)));
    assert!(editor.ready() == Some("again"));
    assert!(!editor.frame(tap(Modifiers::NONE)));
    assert!(editor.draft.retrying());
}

#[test]
fn retry_paste_after_deletion_still_requires_confirmation() {
    let mut editor = emptied_retry();
    assert!(!editor.frame(vec![Event::Paste("again".into())]));
    assert!(editor.ready() == Some("again"));
    assert!(!editor.frame(tap(Modifiers::NONE)));
    assert!(editor.draft.retrying());
}

#[test]
fn cancel_empty_retry_forgets_undo_and_allows_a_new_send() {
    let mut editor = emptied_retry();
    let output = editor.ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            assert!(!editor.draft.draw(ui));
        });
    });
    crate::inbox::tests::click(&output, "Cancel retry", |events| {
        assert!(!editor.frame(events));
    });
    assert!(!editor.draft.retrying());
    editor.frame(vec![]);
    editor.ctx.memory_mut(|m| m.request_focus(editor_id()));
    assert!(!editor.frame(shortcut(Key::Z, Modifiers::COMMAND)));
    assert!(editor.ready() == Some(""));
    assert!(!editor.frame(vec![Event::Paste("new".into())]));
    assert!(editor.ready() == Some("new"));
    assert!(editor.frame(tap(Modifiers::NONE)));
}
