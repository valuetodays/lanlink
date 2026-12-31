//! Device refresh controller. The event stream invalidates, but never patches, snapshots.
use crate::devices::{DeviceView, DevicesPanel};
use crate::preferences::Output;
use crate::status::Status;
use crate::text_status::TextStatus;
use crate::toast::ToastKind;
use crate::watch::{Link, Update, Watch};
use eframe::egui;
use lanlink_core::ipc::ErrorCode;
use lanlink_ipc::subscription::ReceiveError;
use std::io::Write;
use std::time::{Duration, Instant};

const MIN_QUERY_INTERVAL: Duration = Duration::from_millis(250);

fn link_toast(previous: Link, update: Update) -> Option<ToastKind> {
    match (previous, update.link) {
        (Link::Connected, Link::Connected) if update.resync => Some(ToastKind::UpdatesRestored),
        (Link::Connected, Link::Connected) => None,
        (_, Link::Connected) => Some(ToastKind::UpdatesConnected),
        (Link::Connected, _) => Some(ToastKind::UpdatesDisconnected),
        _ => None,
    }
}

struct Schedule {
    link: Link,
    queued: bool,
    next_query: Instant,
}

impl Schedule {
    fn new(now: Instant) -> Self {
        Self {
            link: Link::Connecting,
            queued: false,
            next_query: now,
        }
    }

    // True means an epoch boundary: even a completed in-flight query is obsolete.
    fn update(&mut self, update: Update) -> bool {
        let invalidate = update.resync || self.link != update.link;
        self.link = update.link;
        if invalidate {
            self.queued = self.link == Link::Connected;
        }
        if self.link == Link::Connected && update.peer_changed {
            self.queued = true;
        }
        invalidate
    }

    fn manual(&mut self) {
        if self.link == Link::Connected {
            self.queued = true;
        }
    }

    fn take_query(&mut self, busy: bool, now: Instant) -> bool {
        if self.link != Link::Connected || !self.queued || busy || now < self.next_query {
            return false;
        }
        self.queued = false;
        self.next_query = now + MIN_QUERY_INTERVAL;
        true
    }
}

pub struct LiveDevices {
    panel: DevicesPanel,
    text: TextStatus,
    watch: Option<Watch>,
    schedule: Schedule,
    watch_log_failed: bool,
}

impl LiveDevices {
    #[cfg(test)]
    pub(crate) fn native_panel(&mut self) -> &mut DevicesPanel {
        &mut self.panel
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn request_refresh(&mut self) {
        self.schedule.manual();
    }

    pub fn start(output: Output) -> Self {
        let (watch, link) = match Watch::start(output.clone()) {
            Ok(watch) => (Some(watch), Link::Connecting),
            Err(error) => (None, Link::Failed(ReceiveError::Protocol(error))),
        };
        let mut schedule = Schedule::new(Instant::now());
        schedule.link = link;
        Self {
            panel: DevicesPanel::with_output(output),
            text: TextStatus::default(),
            watch,
            schedule,
            watch_log_failed: false,
        }
    }

    fn apply_update(&mut self, update: Update) -> bool {
        let previous = self.schedule.link;
        let changed = self.schedule.update(update);
        if changed {
            self.panel.invalidate();
            self.text
                .link_changed(self.schedule.link == Link::Connected);
        }
        if let Some(kind) = link_toast(previous, update) {
            self.panel.notify(kind);
        }
        // Startup has its own status request. Only invalidate it across
        // established connection boundaries, never for ordinary peer events.
        changed
            && previous != Link::Connecting
            && (previous == Link::Connected || update.link == Link::Connected)
    }

    pub fn message_alerts(&mut self) -> &mut bool {
        &mut self.panel.inbox.alerts
    }

    pub fn update_alerts(&mut self, ctx: &egui::Context) {
        self.panel.update_alerts(ctx);
    }

    pub fn draw_toast(&mut self, ctx: &egui::Context) {
        self.panel.draw_toast(ctx);
    }

    pub fn poll(&mut self) -> bool {
        let mut invalidate_status = false;
        if self.watch.as_ref().is_some_and(Watch::is_finished) {
            self.watch = None;
            invalidate_status = self.apply_update(Update {
                link: Link::Failed(ReceiveError::Protocol(ErrorCode::Internal)),
                resync: true,
                peer_changed: false,
                log_failed: false,
            });
        }
        if let Some(update) = self.watch.as_ref().map(Watch::take) {
            self.watch_log_failed = update.log_failed;
            invalidate_status |= self.apply_update(update);
        }
        // Invalidate before receiving the result. Keep one slot occupied until
        // the old request finishes, so a reconnect cannot create extra workers.
        if self.panel.inbox.poll() {
            self.text
                .link_changed(self.schedule.link == Link::Connected);
        }
        self.text.poll();
        self.panel.poll();
        let view = &self.panel.reading.view;
        if self.schedule.take_query(self.panel.busy(), Instant::now()) {
            self.panel.refresh();
        } else if self.schedule.queued && matches!(view, DeviceView::Snapshot(_)) {
            // Even a reply just drained above can predate the queued change.
            self.panel.begin_refresh();
        }
        invalidate_status
    }

    fn link_label(&self) -> &'static str {
        match self.schedule.link {
            Link::Connecting => "Connecting to device updates...",
            Link::Connected => "Device updates connected",
            Link::Failed(ReceiveError::Protocol(error)) => Status::Failed(error).label(),
            Link::Failed(_) => "Device updates disconnected",
        }
    }

    pub fn draw(&mut self, ui: &mut egui::Ui) {
        self.text.draw(ui, self.schedule.link == Link::Connected);
        self.panel.inbox.controls(ui, self.text.observed());
        ui.separator();
        ui.heading("Devices");
        ui.label(self.link_label());
        if matches!(self.schedule.link, Link::Failed(_)) {
            ui.label(if self.watch.is_some() {
                "Reconnecting automatically..."
            } else {
                "Restart Desktop to retry subscription"
            });
        }
        if self.watch_log_failed {
            ui.label("Subscription file logging unavailable");
        }
        if ui
            .add_enabled(
                self.schedule.link == Link::Connected && !self.panel.busy(),
                egui::Button::new("Refresh devices"),
            )
            .clicked()
        {
            self.schedule.manual();
            self.panel.begin_refresh();
        }
        if self.schedule.queued && !self.panel.busy() {
            ui.label("Device refresh queued");
        }
        self.panel.draw(ui);
    }

    pub fn discovery_status(&self) -> String {
        if self.schedule.link != Link::Connected {
            return self.link_label().to_owned();
        }
        if self.schedule.queued || self.panel.busy() {
            return "Checking discovery...".to_owned();
        }
        self.panel.reading.view.summary()
    }

    pub fn ready_disabled(&self) -> bool {
        self.schedule.link == Link::Connected
            && self.text.disabled()
            && !self.schedule.queued
            && !self.panel.busy()
            && !self.panel.reading.log_failed
            && !self.watch_log_failed
            && self.panel.reading.view == DeviceView::Disabled
    }
}

// Actual process probe uses the same controller as the GUI.
pub fn probe() -> Result<(), String> {
    let mut live = LiveDevices::start(Output::default());
    let deadline = Instant::now() + Duration::from_secs(45);
    let mut phase = 0;
    while Instant::now() < deadline {
        live.poll();
        if live.watch_log_failed || live.panel.reading.log_failed {
            return Err("live device logging unavailable".to_owned());
        }
        let label = match (phase, live.schedule.link) {
            (0, Link::Failed(ReceiveError::Protocol(ErrorCode::NotRunning)))
                if live.panel.reading.view == DeviceView::Idle =>
            {
                "ABSENT"
            }
            (1, Link::Connected) if live.ready_disabled() => "CONNECTED",
            (2, Link::Failed(ReceiveError::Disconnected))
                if live.panel.reading.view == DeviceView::Idle =>
            {
                "LOST"
            }
            (3, Link::Connected) if live.ready_disabled() => "RECONNECTED",
            _ => {
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
        };
        println!("{label}");
        std::io::stdout()
            .flush()
            .map_err(|_| "live device probe output failed".to_owned())?;
        phase += 1;
        if phase == 4 {
            return Ok(());
        }
    }
    Err("live device probe deadline exceeded".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update(link: Link, resync: bool, peer_changed: bool) -> Update {
        Update {
            link,
            resync,
            peer_changed,
            log_failed: false,
        }
    }

    impl LiveDevices {
        pub(crate) fn settings_fixture() -> Self {
            connected_before_next_slot()
        }
    }

    fn connected_before_next_slot() -> LiveDevices {
        let now = Instant::now();
        let mut live = LiveDevices {
            panel: DevicesPanel::default(),
            text: TextStatus::default(),
            watch: None,
            schedule: Schedule::new(now),
            watch_log_failed: false,
        };
        live.schedule.link = Link::Connected;
        live.schedule.next_query = now + Duration::from_secs(60);
        live.panel.queue_online_reply();
        live.panel.poll();
        assert!(matches!(live.panel.reading.view, DeviceView::Snapshot(_)));
        live
    }

    #[test]
    fn peer_change_hides_online_rows_before_next_slot() {
        let mut live = connected_before_next_slot();
        assert!(!live.apply_update(update(Link::Connected, false, true)));
        assert!(!live.poll());
        assert!(live.schedule.queued && !live.panel.busy());
        live.panel.assert_refresh_hidden();
    }

    #[test]
    fn queued_change_hides_completed_online_reply_before_draw() {
        let mut live = connected_before_next_slot();
        live.panel.reading.view = DeviceView::Checking;
        live.panel.queue_online_reply();
        assert!(!live.apply_update(update(Link::Connected, false, true)));
        assert!(live.panel.busy());
        assert!(!live.poll());
        assert!(live.schedule.queued && !live.panel.busy());
        live.panel.assert_refresh_hidden();
    }

    #[test]
    fn refresh_click_hides_observations_in_the_click_frame() {
        let mut live = connected_before_next_slot();
        let ctx = egui::Context::default();
        let mut frame = |events| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| live.draw(ui));
            })
        };
        let output = frame(vec![]);
        crate::inbox::tests::click(&output, "Refresh devices", |events| {
            frame(events);
        });
        assert!(live.schedule.queued && !live.panel.busy());
        live.panel.assert_refresh_hidden();
    }

    #[test]
    fn status_expires_on_loss_recovery_and_merged_reconnect_only() {
        let mut live = LiveDevices {
            panel: DevicesPanel::default(),
            text: TextStatus::default(),
            watch: None,
            schedule: Schedule::new(Instant::now()),
            watch_log_failed: false,
        };
        let connected = update(Link::Connected, true, false);
        let lost = Link::Failed(ReceiveError::Disconnected);
        assert!(!live.apply_update(connected));
        assert!(!live.apply_update(update(Link::Connected, false, true)));
        assert!(live.apply_update(update(lost, true, false)));
        assert!(!live.apply_update(update(lost, false, false)));
        assert!(live.apply_update(connected));
        assert!(live.apply_update(connected));
        assert!(!live.apply_update(update(Link::Connected, false, false)));
    }

    #[test]
    fn connection_notices_follow_observed_transitions_only() {
        let notice = |old, new| link_toast(old, update(new, false, false));
        let failed = Link::Failed(ReceiveError::Disconnected);
        assert_eq!(
            notice(Link::Connecting, Link::Connected),
            Some(ToastKind::UpdatesConnected)
        );
        assert_eq!(
            notice(Link::Connected, failed),
            Some(ToastKind::UpdatesDisconnected)
        );
        assert_eq!(
            notice(failed, Link::Connected),
            Some(ToastKind::UpdatesConnected)
        );
        assert!(notice(failed, failed).is_none());
        assert!(notice(Link::Connecting, failed).is_none());
        assert!(notice(Link::Connected, Link::Connected).is_none());
    }

    #[test]
    fn merged_reconnect_explains_cleared_conversation_once() {
        let reconnected = update(Link::Connected, true, false);
        assert_eq!(
            link_toast(Link::Connected, reconnected),
            Some(ToastKind::UpdatesRestored)
        );
        let peers = update(Link::Connected, false, true);
        assert!(link_toast(Link::Connected, peers).is_none());
    }

    #[test]
    fn subscribe_before_first_query_and_disconnect_invalidates() {
        let now = Instant::now();
        let mut schedule = Schedule::new(now);
        assert!(!schedule.take_query(false, now));
        assert!(schedule.update(update(Link::Connected, true, false)));
        assert!(schedule.take_query(false, now));
        assert!(!schedule.take_query(false, now));
        assert!(schedule.update(update(
            Link::Failed(ReceiveError::Disconnected),
            true,
            false
        )));
        schedule.manual();
        assert!(!schedule.take_query(false, now + MIN_QUERY_INTERVAL));
        assert!(schedule.update(update(Link::Connected, true, false)));
        assert!(schedule.take_query(false, now + MIN_QUERY_INTERVAL));
    }

    #[test]
    fn coalesce_changes_during_query_and_bound_rate() {
        let now = Instant::now();
        let mut schedule = Schedule::new(now);
        schedule.update(update(Link::Connected, true, false));
        assert!(schedule.take_query(false, now));
        for _ in 0..100 {
            assert!(!schedule.update(update(Link::Connected, false, true)));
        }
        let later = now + MIN_QUERY_INTERVAL;
        assert!(!schedule.take_query(true, later));
        assert!(!schedule.take_query(false, now));
        assert!(schedule.take_query(false, later));
        assert!(!schedule.take_query(false, later + MIN_QUERY_INTERVAL));
    }

    #[test]
    fn reconnect_between_frames_still_invalidates_and_requeries() {
        let now = Instant::now();
        let mut schedule = Schedule::new(now);
        schedule.update(update(Link::Connected, true, false));
        assert!(schedule.take_query(false, now));
        assert!(schedule.update(update(Link::Connected, true, false)));
        assert!(!schedule.take_query(true, now + MIN_QUERY_INTERVAL));
        assert!(schedule.take_query(false, now + MIN_QUERY_INTERVAL));
    }
}
