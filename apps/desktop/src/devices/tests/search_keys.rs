use super::*;
use egui::{Event, ImeEvent, Key, Modifiers};

struct Search {
    ctx: egui::Context,
    panel: DevicesPanel,
}

fn key(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

fn release(button: Key) -> Event {
    let mut event = key(button);
    if let Event::Key { pressed, .. } = &mut event {
        *pressed = false;
    }
    event
}

impl Search {
    fn new(snapshot: PeerSnapshot) -> Self {
        let mut search = Self {
            ctx: egui::Context::default(),
            panel: DevicesPanel::default(),
        };
        accept_view(&mut search.panel, DeviceView::Snapshot(snapshot));
        search.frame(vec![]);
        search.focus();
        search
    }

    fn focus(&mut self) {
        let id = egui::Id::new("device-search");
        self.ctx.memory_mut(|m| m.request_focus(id));
        self.frame(vec![]);
    }

    fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900.0, 320.0),
            )),
            events,
            ..Default::default()
        };
        let output = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                self.panel.draw(ui);
            });
        });
        assert!(output.platform_output.commands.is_empty());
        assert_eq!(self.panel.inbox.enter_intents, 0);
        output
    }

    fn press(&mut self, button: Key) {
        self.frame(vec![key(button)]);
        self.frame(vec![release(button)]);
    }

    fn no_target(&mut self) {
        self.press(Key::Enter);
        assert!(self.panel.selected.is_none());
        assert!(self.panel.conversation.is_none());
        let id = egui::Id::new("device-search");
        assert!(self.ctx.memory(|m| m.has_focus(id)));
    }
}

#[test]
fn unique_result_requires_explicit_selection_and_a_separate_enter() {
    let fresh = snapshot(&[PeerState::Online; 2]);
    let target = fresh.rows()[1].key.clone();
    let mut search = Search::new(fresh);
    search.frame(vec![Event::Text("192.0.2.2".into())]);
    assert_eq!(search.panel.list.indices(), &[1]);
    search.no_target();
    search.press(Key::ArrowDown);
    assert!(search.panel.selected.is_none());
    search.press(Key::Enter);
    assert_eq!(search.panel.selected, Some(target));
    assert!(search.panel.conversation.is_none());
}

#[test]
fn moves_through_filtered_sorted_keys_and_stops_at_both_ends() {
    let mut rows = snapshot(&[PeerState::Online; 3]).rows().to_vec();
    rows[0].key.endpoint.set_port(2428);
    rows[1].peer.state = PeerState::Offline;
    rows[2].key.endpoint = rows[0].key.endpoint;
    rows[2].key.sender_host = b"other".to_vec();
    let mut fourth = rows[1].clone();
    fourth.peer.state = PeerState::Online;
    fourth.key.interface_scope += 1;
    rows.push(fourth);
    for (keys, index) in [
        (vec![Key::ArrowUp], 2),
        (vec![Key::ArrowUp, Key::ArrowDown], 2),
        (vec![Key::ArrowUp, Key::ArrowUp], 1),
        (vec![Key::ArrowDown, Key::ArrowUp], 0),
        (vec![Key::ArrowDown, Key::ArrowDown], 1),
        (vec![Key::ArrowUp, Key::ArrowDown, Key::ArrowUp], 1),
    ] {
        let fresh = snapshot_rows(rows.clone());
        let mut search = Search::new(fresh);
        search.panel.list.sort = Sort::Endpoint;
        search.panel.list.filter = Filter::Online;
        search.panel.controls_changed(&search.ctx);
        let indices = search.panel.list.indices();
        assert_eq!(indices.len(), 3);
        let DeviceView::Snapshot(snapshot) = &search.panel.reading.view else {
            panic!("missing snapshot");
        };
        let expected = snapshot.rows()[indices[index]].key.clone();
        search.no_target();
        for button in keys {
            search.press(button);
            assert!(search.panel.selected.is_none());
        }
        search.press(Key::Enter);
        assert_eq!(search.panel.selected, Some(expected));
    }
}

#[test]
fn editing_or_replacing_the_snapshot_never_reuses_the_old_choice() {
    let mut search = Search::new(snapshot(&[PeerState::Online; 2]));
    search.press(Key::ArrowDown);
    search.frame(vec![Event::Text("192.0.2.1".into())]);
    search.no_target();
    search.press(Key::ArrowDown);
    search.panel.list.sort = Sort::Name;
    search.panel.controls_changed(&search.ctx);
    search.no_target();
    search.press(Key::ArrowUp);
    search.panel.begin_refresh();
    search.no_target();
    let mut row = snapshot(&[PeerState::Online]).rows()[0].clone();
    row.key.sender_host.push(b'x');
    let target = row.key.clone();
    let fresh = snapshot_rows(vec![row]);
    accept_view(&mut search.panel, DeviceView::Snapshot(fresh));
    search.no_target();
    search.press(Key::ArrowDown);
    search.press(Key::Enter);
    assert_eq!(search.panel.selected, Some(target));
}

#[test]
fn composition_repeats_and_mixed_frames_cannot_open_a_device() {
    let mut search = Search::new(snapshot(&[PeerState::Online]));
    search.press(Key::ArrowDown);
    search.frame(vec![Event::Ime(ImeEvent::Enabled)]);
    search.frame(vec![Event::Ime(ImeEvent::Preedit("d".into()))]);
    search.press(Key::ArrowDown);
    let commit = Event::Ime(ImeEvent::Commit("d".into()));
    search.frame(vec![key(Key::Enter), commit]);
    search.frame(vec![release(Key::Enter)]);
    assert!(search.panel.selected.is_none());
    search.frame(vec![Event::Ime(ImeEvent::Disabled)]);
    search.focus();
    search.no_target();
    search.frame(vec![key(Key::ArrowUp), key(Key::Enter)]);
    // Keep Enter held. egui derives repeat from consecutive presses.
    search.frame(vec![release(Key::ArrowUp)]);
    assert!(search.panel.selected.is_none());
    search.press(Key::ArrowDown);
    search.frame(vec![key(Key::Enter)]);
    search.frame(vec![release(Key::Enter)]);
    assert!(search.panel.selected.is_none());
    search.press(Key::Enter);
    assert!(search.panel.selected.is_some());
}

#[test]
fn empty_results_and_focus_loss_demand_a_new_choice() {
    let mut search = Search::new(snapshot(&[PeerState::Stale]));
    search.press(Key::ArrowUp);
    let id = egui::Id::new("device-search");
    search.ctx.memory_mut(|m| m.surrender_focus(id));
    search.frame(vec![]);
    search.focus();
    search.no_target();
    search.frame(vec![Event::Text("absent".into())]);
    search.press(Key::ArrowDown);
    search.press(Key::ArrowUp);
    search.no_target();
}

#[test]
fn up_from_search_reveals_the_last_virtual_row_without_opening_chat() {
    let fresh = snapshot(&[PeerState::Online; 32]);
    let last = fresh.rows()[31].key.clone();
    let mut search = Search::new(fresh);
    search.panel.list.sort = Sort::Endpoint;
    search.panel.controls_changed(&search.ctx);
    search.press(Key::ArrowUp);
    let output = search.frame(vec![]);
    assert!(output.shapes.iter().any(|shape| {
        let egui::Shape::Text(text) = &shape.shape else {
            return false;
        };
        let center = text.pos + text.galley.size() * 0.5;
        text.galley.text().contains("192.0.2.32:2425") && shape.clip_rect.contains(center)
    }));
    assert!(search.panel.selected.is_none());
    search.press(Key::Enter);
    assert_eq!(search.panel.selected, Some(last));
    assert!(search.panel.conversation.is_none());
}
