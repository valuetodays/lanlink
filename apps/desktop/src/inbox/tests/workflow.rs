use super::*;
use crate::draft::Draft;

const START: &str = "Start receiving";
const STOP: &str = "Stop and clear";
const LOCAL_OFF: &str = "Desktop is not subscribed.";
const MISMATCH: &str = "Desktop subscription does not match the daemon. Sending paused.";

fn shows(output: &egui::FullOutput, label: &str) -> bool {
    output
        .shapes
        .iter()
        .any(|shape| matches!(&shape.shape, egui::Shape::Text(t) if t.galley.text() == label))
}

#[derive(Default)]
struct Panel {
    ctx: egui::Context,
    inbox: Inbox,
    draft: Draft,
    starts: Vec<TextAvailability>,
}

impl Panel {
    fn draw(
        &mut self,
        status: Option<TextAvailability>,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let peer = key();
        self.draft.bind(&self.ctx, Some(&peer));
        self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                self.inbox.controls_with(ui, status, |_, state| {
                    self.starts.push(state);
                });
                self.inbox.compose(ui, &peer, true, &mut self.draft);
            });
        })
    }

    fn observe(&mut self, state: TextAvailability) -> egui::FullOutput {
        self.draw(Some(state), vec![])
    }

    fn activate(&mut self, state: TextAvailability) {
        let output = self.observe(state);
        click(&output, START, |events| {
            self.draw(Some(state), events);
        });
        assert_eq!(self.starts, [state]);
    }
}

#[test]
fn release_does_not_subscribe_to_a_different_observation() {
    for (old, new) in [
        (Active(7), Active(8)),
        (Pending, Active(7)),
        (Active(7), Pending),
    ] {
        let mut panel = Panel::default();
        let output = panel.observe(old);
        let mut state = old;
        click(&output, START, |events| {
            panel.draw(Some(state), events);
            state = new;
        });
        assert!(panel.starts.is_empty());
        panel.activate(new);
    }
}

#[test]
fn interrupted_press_cannot_resume_after_a_status_gap_or_reset() {
    for reset in [false, true] {
        let mut panel = Panel::default();
        let state = Active(7);
        let output = panel.observe(state);
        let mut pressed = false;
        click(&output, START, |events| {
            if pressed {
                if reset {
                    panel.inbox.reset();
                } else {
                    let gap = panel.draw(None, vec![]);
                    assert!(!shows(&gap, START));
                }
            }
            panel.draw(Some(state), events);
            pressed = true;
        });
        assert!(panel.starts.is_empty());
        panel.activate(state);
    }
}

#[test]
fn online_peer_without_messaging_cannot_start_or_send() {
    let mut panel = Panel::default();
    for state in [None, Some(Disabled), Some(Closed)] {
        let output = panel.draw(state, vec![]);
        for action in [START, STOP, "Send", "Send again"] {
            assert!(!shows(&output, action));
        }
        assert!(panel.inbox.worker.is_none());
    }
    assert!(panel.starts.is_empty());
}

#[test]
fn active_daemon_is_not_a_local_subscription() {
    for state in [Pending, Active(7)] {
        let mut panel = Panel::default();
        let output = panel.observe(state);
        assert!(shows(&output, LOCAL_OFF));
        assert!(shows(&output, START));
        assert!(!shows(&output, STOP));
        assert!(!shows(&output, "Send"));
        assert!(panel.starts.is_empty());
        panel.activate(state);
    }
}

#[test]
fn session_mismatch_blocks_send_until_the_local_session_matches() {
    let mut panel = Panel::default();
    let (_tx, updates) = sync_channel(1);
    let (_end, ended) = sync_channel(1);
    panel.inbox.worker = Some(Worker {
        cancel: Default::default(),
        updates,
        ended,
    });
    let waiting = panel.observe(Active(7));
    assert!(!shows(&waiting, "Send"));
    assert!(panel.inbox.apply(Update::Accepted(7)));
    let ready = panel.observe(Active(7));
    assert!(shows(&ready, "Send"));
    assert!(!shows(&ready, MISMATCH));
    let changed = panel.observe(Active(8));
    assert!(shows(&changed, STOP));
    assert!(!shows(&changed, "Send"));
    assert!(!shows(&changed, START));
    assert!(shows(&changed, MISMATCH));
    assert!(panel.starts.is_empty());
    assert_eq!(panel.inbox.session, Some(7));
    let restored = panel.observe(Active(7));
    assert!(shows(&restored, "Send"));
    assert!(!shows(&restored, MISMATCH));
}

#[test]
fn stop_and_clear_does_not_rejoin_an_active_daemon() {
    let mut panel = Panel::default();
    let (_tx, updates) = sync_channel(1);
    let (end, ended) = sync_channel(1);
    panel.inbox.worker = Some(Worker {
        cancel: Default::default(),
        updates,
        ended,
    });
    receive_for_sidebar(&mut panel.inbox, &key(), 1);
    let output = panel.observe(Active(7));
    click(&output, STOP, |events| {
        panel.draw(Some(Active(7)), events);
    });
    assert!(panel.inbox.stopping());
    assert_eq!(panel.inbox.unread(&key()), 0);
    let stopping = panel.observe(Active(7));
    assert!(!shows(&stopping, START));
    assert!(!shows(&stopping, "Send"));
    end.send(ReceiveError::Cancelled).unwrap();
    assert!(panel.inbox.poll());
    assert!(panel.inbox.take_clear_drafts());
    assert!(panel.inbox.error.is_none());
    let stopped = panel.observe(Active(7));
    assert!(shows(&stopped, LOCAL_OFF));
    assert!(shows(&stopped, START));
    assert!(!shows(&stopped, "Send"));
    assert!(panel.starts.is_empty());
    assert!(panel.inbox.worker.is_none());
}
