//! One child, one polling thread, two synthetic users requests.
use super::*;
use std::fmt::Write as _;

struct Trace {
    origin: Instant,
    events: Vec<(&'static str, Instant)>,
    first: Option<Instant>,
}

thread_local! {
    static TRACE: RefCell<Option<Trace>> = const { RefCell::new(None) };
}

pub(super) fn start() {
    TRACE.with_borrow_mut(|slot| {
        *slot = Some(Trace {
            origin: Instant::now(),
            events: Vec::with_capacity(512),
            first: None,
        });
    });
}

impl Trace {
    fn push(&mut self, key: &'static str, time: Instant) {
        assert!(self.events.len() < 512);
        self.events.push((key, time));
    }
}

pub(crate) fn at(key: &'static str, time: Instant) {
    TRACE.with_borrow_mut(|slot| {
        if let Some(trace) = slot {
            trace.push(key, time);
        }
    });
}

pub(crate) fn decoded(deadline: Instant) {
    TRACE.with_borrow_mut(|slot| {
        if let Some(trace) = slot {
            let now = Instant::now();
            trace.push("open", deadline - ipc::FRAME_BUDGET);
            trace.push("hard", deadline);
            trace.push("decode", now);
            assert!(trace.first.replace(deadline).is_none());
        }
    });
}

pub(crate) fn written(deadline: Instant) {
    TRACE.with_borrow_mut(|slot| {
        if let Some(trace) = slot
            && trace.first == Some(deadline)
        {
            trace.push("write", Instant::now());
            trace.first = None;
        }
    });
}

pub(super) fn finish() {
    if let Some(trace) = TRACE.take() {
        assert!(trace.first.is_none());
        let mut line = String::from("TIMING");
        for (key, time) in trace.events {
            let ns = time
                .checked_duration_since(trace.origin)
                .unwrap()
                .as_nanos();
            write!(line, " {key}={ns}").unwrap();
        }
        println!("{line}");
    }
}
