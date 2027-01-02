use super::*;
use crate::inbox::Worker;
use crate::inbox::tests::{click, key};

#[derive(Default)]
struct Composer {
    ctx: egui::Context,
    inbox: Inbox,
    draft: Draft,
    targets: Vec<PeerKey>,
}

impl Composer {
    fn draw(&mut self, peer: &PeerKey, events: Vec<egui::Event>) -> egui::FullOutput {
        self.draft.bind(&self.ctx, Some(peer));
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let session = self.inbox.compose_intent(ui, peer, true, &mut self.draft);
                if let Some(id) = session {
                    assert_eq!(id, 7);
                    self.targets.push(peer.clone());
                }
            });
        })
    }

    fn prepare(&mut self, peer: &PeerKey, text: &str, retry: bool) {
        self.draw(peer, vec![]);
        if retry {
            assert!(self.draft.stage_retry(&self.ctx, peer, text));
        } else {
            let id = egui::Id::new("conversation-draft");
            self.ctx.memory_mut(|m| m.request_focus(id));
            self.draw(peer, vec![egui::Event::Paste(text.into())]);
        }
        assert_eq!(self.draft.text_for(peer), Some(text));
    }
}

fn switch_while_held(other: PeerKey, retry: bool, action: &str) {
    let first = key();
    let mut chat = Composer::default();
    let (_tx, updates) = sync_channel(1);
    let (_end, ended) = sync_channel(1);
    chat.inbox.worker = Some(Worker {
        cancel: Default::default(),
        updates,
        ended,
    });
    chat.inbox.session = Some(7);
    chat.inbox.observed = Some(TextAvailability::Active(7));
    chat.prepare(&other, "second", retry);
    chat.prepare(&first, "first", retry);
    let output = chat.draw(&first, vec![]);
    let mut current = &first;
    click(&output, action, |events| {
        chat.draw(current, events);
        current = &other;
    });
    assert!(chat.targets.is_empty());
    assert_eq!(chat.draft.text_for(&other), Some("second"));
    assert_eq!(chat.draft.retrying(), retry);
    let fresh = chat.draw(&other, vec![]);
    click(&fresh, action, |events| {
        chat.draw(&other, events);
    });
    if action == "Clear draft" {
        assert_eq!(chat.draft.text_for(&other), Some(""));
        assert!(chat.targets.is_empty());
    } else {
        assert_eq!(chat.targets, [other]);
    }
    chat.draw(&first, vec![]);
    assert_eq!(chat.draft.text_for(&first), Some("first"));
    assert_eq!(chat.draft.retrying(), retry);
}

#[test]
fn held_send_cannot_follow_a_host_change() {
    let mut other = key();
    other.sender_host.push(b'2');
    switch_while_held(other, false, "Send");
}

#[test]
fn held_retry_cannot_follow_an_interface_change() {
    let mut other = key();
    other.interface_scope += 1;
    switch_while_held(other, true, "Send again");
}

#[test]
fn held_clear_cannot_follow_a_name_change() {
    let mut other = key();
    other.sender_name.push(b'2');
    switch_while_held(other, true, "Clear draft");
}

#[test]
fn held_send_cannot_follow_a_port_change() {
    let mut other = key();
    other.endpoint.set_port(2426);
    switch_while_held(other, false, "Send");
}
