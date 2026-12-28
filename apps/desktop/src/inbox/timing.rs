//! One armed operation at a time in the isolated, exact-test process.
use super::Update;
use lanlink_core::text_send::SendStatus;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

pub(crate) mod wake;

static TRACE: OnceLock<Mutex<Option<Trace>>> = OnceLock::new();

struct Trace {
    epoch: u64,
    index: u64,
    outgoing: bool,
    marks: [Option<Instant>; 4],
}

pub(super) fn arm(epoch: u64, index: usize, outgoing: bool) {
    let slot = TRACE.get_or_init(|| Mutex::new(None));
    let mut guard = slot.lock().unwrap();
    assert!(guard.is_none());
    *guard = Some(Trace {
        epoch,
        index: index as u64,
        outgoing,
        marks: [None; 4],
    });
}

pub(super) fn mark(index: usize) {
    if let Some(slot) = TRACE.get() {
        let mut guard = slot.lock().unwrap();
        let trace = guard.as_mut().unwrap();
        assert!(trace.outgoing);
        assert!(trace.marks[index].replace(Instant::now()).is_none());
    }
}

pub(super) fn posting(item: &Update) {
    let Some(slot) = TRACE.get() else {
        return;
    };
    let mut guard = slot.lock().unwrap();
    match item {
        Update::Accepted(_) => return,
        Update::Message(incoming) => {
            let trace = guard.as_ref().unwrap();
            assert!(!trace.outgoing);
            assert_eq!(incoming.message.session, trace.epoch);
            let packet = u64::from(incoming.message.packet_number);
            assert_eq!(packet, 500 + 2 * trace.index);
        }
        Update::Status(event) => {
            if !event.status.is_terminal() {
                return;
            }
            let trace = guard.as_ref().unwrap();
            assert!(trace.outgoing);
            assert_eq!(event.id.session, trace.epoch);
            assert_eq!(event.id.sequence, trace.index + 1);
            assert_eq!(event.status, SendStatus::AckMatched);
        }
    }
    let trace = guard.as_mut().unwrap();
    assert!(trace.marks[3].replace(Instant::now()).is_none());
}

pub(super) fn finish(start: Instant) -> [u128; 4] {
    let trace = TRACE.get().unwrap().lock().unwrap().take().unwrap();
    assert!(trace.marks[3].is_some());
    let expected = trace.outgoing;
    assert!(trace.marks[..3].iter().all(|m| m.is_some() == expected));
    let offset = |at: Instant| at.checked_duration_since(start).unwrap().as_nanos();
    trace.marks.map(|mark| mark.map_or(0, offset))
}

thread_local! {
    static VISIBLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn reset_visibility() {
    VISIBLE.set(false);
}

pub(super) fn visible() -> bool {
    VISIBLE.get()
}

pub(super) fn record_visible(body: &str, status: Option<&str>) {
    let Some(slot) = TRACE.get() else {
        return;
    };
    let guard = slot.lock().unwrap();
    let Some(trace) = guard.as_ref() else {
        return;
    };
    let index = trace.index;
    let matches = if trace.outgoing {
        status.is_some_and(|label| label.starts_with("ACK matched."))
            && body == format!("测量-{index}")
    } else {
        status.is_none() && body == format!("probe-in-{index}")
    };
    if matches {
        VISIBLE.set(true);
    }
}

static DISCONNECTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

pub(super) fn ended(error: super::ReceiveError) {
    if TRACE.get().is_some() {
        let disconnected = error == super::ReceiveError::Disconnected;
        DISCONNECTED.set(disconnected).unwrap();
    }
}

pub(super) fn disconnected() -> bool {
    DISCONNECTED.get() == Some(&true)
}
