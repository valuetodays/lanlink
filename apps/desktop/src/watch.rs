//! Bounded, read-only subscription bridge for the desktop refresh controller.
use crate::preferences::Output;
use lanlink_core::ipc::ErrorCode;
use lanlink_core::logging::{Event, Level};
use lanlink_ipc::subscription::{ReceiveError, Subscription, SubscriptionEvent};
use std::io::Write;
use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, Ordering},
};
use std::thread;
use std::time::{Duration, Instant};

const RETRY: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Link {
    Connecting,
    Connected,
    Failed(ReceiveError),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Update {
    pub link: Link,
    // Sticky until consumed: even a complete disconnect/reconnect between
    // UI frames requires a new authoritative snapshot.
    pub resync: bool,
    pub peer_changed: bool,
    pub log_failed: bool,
}

impl Default for Update {
    fn default() -> Self {
        Self {
            link: Link::Connecting,
            resync: false,
            peer_changed: false,
            log_failed: false,
        }
    }
}

impl Update {
    fn transition(&mut self, link: Link, log_failed: bool) {
        if self.link != link {
            self.link = link;
            self.resync = true;
            self.peer_changed = false;
            self.log_failed = log_failed;
        }
    }

    fn observe(&mut self, event: &SubscriptionEvent) {
        if self.link == Link::Connected && matches!(event, SubscriptionEvent::Peer(_)) {
            self.peer_changed = true;
        }
    }

    fn take(&mut self) -> Self {
        let result = *self;
        self.resync = false;
        self.peer_changed = false;
        result
    }
}

fn transition(shared: &Mutex<Update>, link: Link, output: &Output) {
    transition_with(shared, link, || {
        output
            .logger()
            .and_then(|logger| {
                logger.record(Event {
                    level: if link == Link::Connected {
                        Level::Info
                    } else {
                        Level::Warn
                    },
                    component: "ipc",
                    name: "subscription_changed",
                    request_id: None,
                    result: Some(if link == Link::Connected { 0 } else { 1 }),
                    elapsed: None,
                })
            })
            .is_err()
    });
}

fn transition_with(shared: &Mutex<Update>, link: Link, log: impl FnOnce() -> bool) {
    let mailbox = || shared.lock().unwrap_or_else(PoisonError::into_inner);
    let mut update = mailbox();
    if update.link == link {
        return;
    }
    // Only the watch worker writes link states. Publish a loss before any
    // filesystem work so the UI can invalidate the previous session now.
    let lost = update.link == Link::Connected;
    if lost {
        let previous_error = update.log_failed;
        update.transition(link, previous_error);
    }
    drop(update);
    let log_failed = log();
    if lost {
        // The UI may already have consumed resync while logging.
        mailbox().log_failed = log_failed;
    } else {
        mailbox().transition(link, log_failed);
    }
}

fn run(shared: &Mutex<Update>, stop: &AtomicBool, output: &Output) {
    let id = format!("desktop-{}-subscribe", std::process::id());
    while !stop.load(Ordering::Relaxed) {
        let error = match Subscription::connect(&id, stop) {
            Ok(mut subscription) => {
                transition(shared, Link::Connected, output);
                loop {
                    match subscription.receive_next(None, stop) {
                        Ok(event) => shared
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .observe(&event),
                        Err(error) => break error,
                    }
                }
            }
            Err(error) => error,
        };
        if stop.load(Ordering::Relaxed) {
            return;
        }
        transition(shared, Link::Failed(error), output);
        let deadline = Instant::now() + RETRY;
        while !stop.load(Ordering::Relaxed) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(50));
        }
    }
}

pub struct Watch {
    shared: Arc<Mutex<Update>>,
    stop: Arc<AtomicBool>,
    worker: thread::JoinHandle<()>,
}

impl Watch {
    pub fn start(output: Output) -> Result<Self, ErrorCode> {
        let shared = Arc::new(Mutex::new(Update::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let worker_shared = Arc::clone(&shared);
        let worker_stop = Arc::clone(&stop);
        let worker = thread::Builder::new()
            .name("desktop-subscription".to_owned())
            .spawn(move || run(&worker_shared, &worker_stop, &output))
            .map_err(|_| ErrorCode::Internal)?;
        Ok(Self {
            shared,
            stop,
            worker,
        })
    }

    pub fn is_finished(&self) -> bool {
        self.worker.is_finished()
    }

    pub fn take(&self) -> Update {
        if self.is_finished() {
            return Update {
                link: Link::Failed(ReceiveError::Protocol(ErrorCode::Internal)),
                resync: true,
                peer_changed: false,
                log_failed: false,
            };
        }
        self.shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // Do not join on the UI thread. The existing native client handles
        // cancellable receive; connect and frame budgets bound pending work.
        self.stop.store(true, Ordering::Relaxed);
    }
}

// Dedicated CI entry, not a mock. The script owns daemon lifecycle.
// Report only phases, never event payloads or device identities.
pub fn probe() -> Result<(), String> {
    let watch = Watch::start(Output::default()).map_err(|_| "watch start failed".to_owned())?;
    let deadline = Instant::now() + Duration::from_secs(45);
    let mut phase = 0;
    while Instant::now() < deadline {
        let update = watch.take();
        if update.log_failed {
            return Err("subscription logging unavailable".to_owned());
        }
        let label = match (phase, update.link) {
            (0, Link::Failed(ReceiveError::Protocol(ErrorCode::NotRunning))) => "ABSENT",
            (1, Link::Connected) if update.resync => "CONNECTED",
            (2, Link::Failed(ReceiveError::Disconnected)) if update.resync => "LOST",
            (3, Link::Connected) if update.resync => "RECONNECTED",
            _ => {
                thread::sleep(Duration::from_millis(20));
                continue;
            }
        };
        println!("{label}");
        std::io::stdout()
            .flush()
            .map_err(|_| "watch probe output failed".to_owned())?;
        phase += 1;
        if phase == 4 {
            return Ok(());
        }
    }
    Err("watch probe deadline exceeded".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lanlink_core::ipc::peer_events::PeerEvent;
    use lanlink_core::ipc::subscription::FixtureEvent;
    use lanlink_core::peer_table::{ChangeKind, PeerChange, PeerKey};

    #[test]
    fn disconnect_is_visible_before_logging_finishes() {
        let shared = Mutex::new(Update {
            link: Link::Connected,
            peer_changed: true,
            ..Update::default()
        });
        let lost = Link::Failed(ReceiveError::Disconnected);
        transition_with(&shared, lost, || {
            let observed = shared.try_lock().unwrap().take();
            assert_eq!(observed.link, lost);
            assert!(observed.resync && !observed.peer_changed);
            true
        });
        let after = shared.lock().unwrap().take();
        assert!(after.log_failed && !after.resync);
        transition_with(&shared, lost, || panic!("duplicate log"));
        transition_with(&shared, Link::Connected, || false);
        let restored = shared.lock().unwrap().take();
        assert_eq!(restored.link, Link::Connected);
        assert!(restored.resync && !restored.log_failed);
    }

    #[test]
    fn logging_does_not_consume_an_unobserved_disconnect() {
        let shared = Mutex::new(Update {
            link: Link::Connected,
            log_failed: true,
            ..Update::default()
        });
        let lost = Link::Failed(ReceiveError::Disconnected);
        transition_with(&shared, lost, || false);
        let observed = shared.lock().unwrap().take();
        assert_eq!(observed.link, lost);
        assert!(observed.resync && !observed.log_failed);
        assert!(!shared.lock().unwrap().take().resync);
    }

    #[test]
    fn reconnect_is_sticky_and_invalidates_prior_peer_signal() {
        let mut update = Update::default();
        update.transition(Link::Connected, false);
        assert!(update.take().resync);
        assert!(!update.take().resync);
        update.peer_changed = true;
        update.transition(Link::Failed(ReceiveError::Disconnected), false);
        update.transition(Link::Connected, false);
        let result = update.take();
        assert_eq!(result.link, Link::Connected);
        assert!(result.resync);
        assert!(!result.peer_changed);
        assert!(!update.take().resync);
    }

    #[test]
    fn peer_events_coalesce_and_fixture_is_ignored() {
        let mut update = Update::default();
        update.transition(Link::Connected, false);
        update.take();
        update.observe(&SubscriptionEvent::Fixture(FixtureEvent {
            subscription_id: "s".into(),
            event_id: "e-1".into(),
            text: "synthetic".into(),
        }));
        assert!(!update.take().peer_changed);
        for kind in [
            ChangeKind::Discovered,
            ChangeKind::Updated,
            ChangeKind::Stale,
            ChangeKind::Offline,
            ChangeKind::Reappeared,
            ChangeKind::Forgotten,
        ] {
            update.observe(&SubscriptionEvent::Peer(PeerEvent {
                subscription_id: "s".into(),
                event_id: "e".into(),
                change: PeerChange {
                    kind,
                    key: PeerKey {
                        interface_scope: 1,
                        endpoint: "192.0.2.1:2425".parse().unwrap(),
                        sender_name: b"demo".to_vec(),
                        sender_host: b"host".to_vec(),
                    },
                },
            }));
        }
        assert!(update.take().peer_changed);
        assert!(!update.take().peer_changed);
    }

    #[test]
    fn same_failure_does_not_repeat_resync_and_log_failure_is_visible() {
        let mut update = Update::default();
        let failure = Link::Failed(ReceiveError::Protocol(ErrorCode::SubscriptionOverflow));
        update.transition(failure, true);
        assert!(update.take().resync);
        update.transition(failure, false);
        let result = update.take();
        assert!(!result.resync);
        assert!(result.log_failed);
        update.transition(Link::Connected, false);
        assert!(!update.take().log_failed);
    }
}
