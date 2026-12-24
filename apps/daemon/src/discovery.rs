//! Single-threaded discovery lifecycle. Only an already authorized, bound
//! source may be supplied by the caller; this module never chooses an adapter.
use lanlink_core::peer_table::{PeerChange, PeerTable};
use lanlink_core::subscriptions::Hub;
use lanlink_network::discovery_session::DiscoverySession;
use std::io;
use std::time::{Duration, Instant};

pub trait Source {
    fn poll(&mut self, now: Duration) -> io::Result<Vec<PeerChange>>;
    fn peers(&self) -> Option<&PeerTable>;
    // Terminal even on error.
    fn stop(&mut self, now: Duration) -> io::Result<()>;
    fn abort(&mut self);
}

impl Source for DiscoverySession {
    fn poll(&mut self, now: Duration) -> io::Result<Vec<PeerChange>> {
        DiscoverySession::poll(self, now)
    }

    fn peers(&self) -> Option<&PeerTable> {
        DiscoverySession::peers(self)
    }

    fn stop(&mut self, now: Duration) -> io::Result<()> {
        DiscoverySession::stop(self, now).map(|_| ())
    }

    fn abort(&mut self) {
        DiscoverySession::abort(self);
    }
}

pub struct DiscoveryOwner<S: Source> {
    source: Option<S>,
    start: Instant,
    started: bool,
}

impl<S: Source> DiscoveryOwner<S> {
    pub fn new(source: Option<S>) -> Self {
        Self {
            source,
            start: Instant::now(),
            started: false,
        }
    }

    /// True exactly once on terminal source or publication failure. Drop all
    /// queued observations and disconnect existing subscribers on this tick.
    /// Continue to serve local control and disabled users; never retry.
    pub fn poll(&mut self, hub: &mut Hub) -> bool {
        let Some(source) = self.source.as_mut() else {
            return false;
        };
        let valid = match source.poll(self.start.elapsed()) {
            Ok(changes) if source.peers().is_some() => changes
                .iter()
                .all(|change| hub.publish_peer(change).is_ok()),
            _ => false,
        };
        if valid {
            self.started = true;
            return false;
        }
        self.abort();
        hub.invalidate_subscriptions();
        true
    }

    pub fn peers(&self) -> Option<&PeerTable> {
        self.source.as_ref().and_then(Source::peers)
    }

    /// Called after the IPC owner loop terminates normally. EXIT is attempted
    /// once by the source; there is no publication or further session polling.
    pub fn stop(&mut self) -> io::Result<()> {
        if let Some(mut source) = self.source.take() {
            if self.started {
                source.stop(self.start.elapsed())?;
            } else {
                // Cancellation before the first successful poll: no EXIT.
                source.abort();
            }
        }
        Ok(())
    }

    fn abort(&mut self) {
        if let Some(mut source) = self.source.take() {
            source.abort();
        }
    }
}

impl<S: Source> Drop for DiscoveryOwner<S> {
    fn drop(&mut self) {
        self.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lanlink_core::peer_table::PeerPolicy;
    use std::cell::Cell;
    use std::rc::Rc;

    struct Fake {
        table: Option<PeerTable>,
        stops: Rc<Cell<usize>>,
        aborts: Rc<Cell<usize>>,
        fail_stop: bool,
    }

    impl Source for Fake {
        fn poll(&mut self, _: Duration) -> io::Result<Vec<PeerChange>> {
            Ok(Vec::new())
        }

        fn peers(&self) -> Option<&PeerTable> {
            self.table.as_ref()
        }

        fn stop(&mut self, _: Duration) -> io::Result<()> {
            self.stops.set(self.stops.get() + 1);
            self.table = None;
            if self.fail_stop {
                return Err(io::Error::other("synthetic stop failure"));
            }
            Ok(())
        }

        fn abort(&mut self) {
            self.aborts.set(self.aborts.get() + 1);
            self.table = None;
        }
    }

    fn fake(fail_stop: bool) -> Fake {
        Fake {
            table: Some(PeerTable::new(PeerPolicy::default()).unwrap()),
            stops: Rc::default(),
            aborts: Rc::default(),
            fail_stop,
        }
    }

    #[test]
    fn graceful_stop_once_even_on_failure_and_drop_aborts() {
        for fail in [false, true] {
            let source = fake(fail);
            let stops = Rc::clone(&source.stops);
            let aborts = Rc::clone(&source.aborts);
            let mut owner = DiscoveryOwner::new(Some(source));
            assert!(!owner.poll(&mut Hub::default()));
            assert!(owner.peers().is_some());
            assert_eq!(owner.stop().is_err(), fail);
            assert!(owner.peers().is_none());
            owner.stop().unwrap();
            drop(owner);
            assert_eq!(stops.get(), 1);
            assert_eq!(aborts.get(), 0);
        }
        let source = fake(false);
        let stops = Rc::clone(&source.stops);
        let aborts = Rc::clone(&source.aborts);
        drop(DiscoveryOwner::new(Some(source)));
        assert_eq!(stops.get(), 0);
        assert_eq!(aborts.get(), 1);
    }

    #[test]
    fn cancellation_before_first_poll_aborts_without_exit() {
        let source = fake(false);
        let stops = Rc::clone(&source.stops);
        let aborts = Rc::clone(&source.aborts);
        let mut owner = DiscoveryOwner::new(Some(source));
        owner.stop().unwrap();
        owner.stop().unwrap();
        assert!(owner.peers().is_none());
        assert_eq!(stops.get(), 0);
        assert_eq!(aborts.get(), 1);
    }

    #[test]
    fn vanished_source_invalidates_queue_once_and_keeps_ids_monotonic() {
        let mut source = fake(false);
        source.table = None;
        let aborts = Rc::clone(&source.aborts);
        let mut owner = DiscoveryOwner::new(Some(source));
        let mut hub = Hub::default();
        let old = hub.subscribe().unwrap();
        assert_eq!(hub.publish_fixture("old").unwrap(), "e-1");
        assert!(owner.poll(&mut hub));
        assert!(!hub.is_subscribed(old));
        assert!(owner.peers().is_none());
        let fresh = hub.subscribe().unwrap();
        assert_ne!(fresh, old);
        assert!(!owner.poll(&mut hub));
        assert!(hub.is_subscribed(fresh));
        assert_eq!(hub.pop(fresh), Ok(None));
        assert_eq!(hub.publish_fixture("new").unwrap(), "e-2");
        assert_eq!(aborts.get(), 1);
    }
}
