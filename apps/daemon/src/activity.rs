//! Disposable Linux timing experiment. The owner consumes one bit per poll.
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[cfg(lanlink_ci_poll_ms = "activity")]
pub(super) static ACTIVITY: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
pub(super) struct Window {
    last: Option<Instant>,
}

impl Window {
    pub(super) fn interval(&mut self, now: Instant, signal: &AtomicBool) -> u64 {
        if signal.swap(false, Ordering::Relaxed) {
            self.last = Some(now);
        }
        let Some(last) = self.last else {
            return 50;
        };
        if now.duration_since(last) < Duration::from_millis(800) {
            return 10;
        }
        self.last = None;
        50
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_polls_do_not_extend_activity() {
        let signal = AtomicBool::new(false);
        let mut window = Window::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(window.interval(start, &signal), 50);
        signal.store(true, Ordering::Relaxed);
        signal.store(true, Ordering::Relaxed);
        assert_eq!(window.interval(at(50), &signal), 10);
        assert!(!signal.load(Ordering::Relaxed));
        assert_eq!(window.interval(at(849), &signal), 10);
        assert_eq!(window.interval(at(850), &signal), 50);
        assert_eq!(window.interval(at(900), &signal), 50);
    }

    #[test]
    fn refresh_and_resume_use_the_most_recent_poll() {
        let signal = AtomicBool::new(true);
        let mut window = Window::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(window.interval(start, &signal), 10);
        signal.store(true, Ordering::Relaxed);
        assert_eq!(window.interval(at(600), &signal), 10);
        assert_eq!(window.interval(at(800), &signal), 10);
        assert_eq!(window.interval(at(1400), &signal), 50);
        signal.store(true, Ordering::Relaxed);
        assert_eq!(window.interval(at(5000), &signal), 10);
        assert_eq!(window.interval(at(6000), &signal), 50);
    }
}
