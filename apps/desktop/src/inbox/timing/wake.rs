//! Only the exact native test registers a window. Workers never own the app.
use super::Update;
use eframe::egui;
use lanlink_core::text_send::SendStatus;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, Weak};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Source {
    Receive,
    Reply,
    Ack,
    ReceiveAndAck,
}

static WINDOW: OnceLock<Weak<Wake>> = OnceLock::new();

pub(crate) struct Wake {
    ctx: egui::Context,
    source: Source,
    pending: AtomicBool,
    requests: AtomicUsize,
}

impl Wake {
    fn new(ctx: &egui::Context, source: Source) -> Arc<Self> {
        Arc::new(Self {
            ctx: ctx.clone(),
            source,
            pending: AtomicBool::new(false),
            requests: AtomicUsize::new(0),
        })
    }

    pub(crate) fn install(ctx: &egui::Context, source: Source) -> Arc<Self> {
        let window = Self::new(ctx, source);
        assert!(WINDOW.set(Arc::downgrade(&window)).is_ok());
        window
    }

    pub(crate) fn begin_update(&self) {
        self.pending.store(false, Ordering::Release);
    }

    pub(crate) fn count(&self) -> usize {
        self.requests.load(Ordering::Acquire)
    }
}

pub(crate) fn released() -> bool {
    WINDOW.get().and_then(Weak::upgrade).is_none()
}

pub(in crate::inbox) fn classify(item: &Update) -> Option<Source> {
    match item {
        Update::Message(_) => Some(Source::Receive),
        Update::Status(event) if event.status == SendStatus::AckMatched => Some(Source::Ack),
        _ => None,
    }
}

pub(crate) fn delivered(source: Option<Source>, success: bool) {
    if let Some(window) = WINDOW.get() {
        notify(window, source, success);
    }
}

fn notify(window: &Weak<Wake>, source: Option<Source>, success: bool) {
    if !success {
        return;
    }
    let Some(wake) = window.upgrade() else {
        return;
    };
    let selected = match wake.source {
        Source::ReceiveAndAck => matches!(source, Some(Source::Receive | Source::Ack)),
        single => source == Some(single),
    };
    if !selected || wake.pending.swap(true, Ordering::AcqRel) {
        return;
    }
    wake.requests.fetch_add(1, Ordering::Release);
    wake.ctx.request_repaint();
}

#[test]
fn only_selected_success_wakes_once_until_update() {
    let window = Wake::new(&egui::Context::default(), Source::Receive);
    let weak = Arc::downgrade(&window);
    notify(&weak, Some(Source::Reply), true);
    notify(&weak, Some(Source::Ack), true);
    notify(&weak, classify(&Update::Accepted(1)), true);
    notify(&weak, Some(Source::Receive), false);
    assert_eq!(window.count(), 0);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| notify(&weak, Some(Source::Receive), true));
        }
    });
    assert_eq!(window.count(), 1);
    window.begin_update();
    notify(&weak, Some(Source::Receive), true);
    assert_eq!(window.count(), 2);
    drop(window);
    notify(&weak, Some(Source::Receive), true);
    assert!(weak.upgrade().is_none());
}

#[test]
fn unwind_releases_window_before_late_reply() {
    let mut weak = Weak::new();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let window = Wake::new(&egui::Context::default(), Source::Reply);
        weak = Arc::downgrade(&window);
        panic!("synthetic window failure");
    }));
    assert!(result.is_err());
    notify(&weak, Some(Source::Reply), true);
    assert!(weak.upgrade().is_none());
}

#[test]
fn receive_and_ack_share_one_pending_request() {
    let window = Wake::new(&egui::Context::default(), Source::ReceiveAndAck);
    let weak = Arc::downgrade(&window);
    notify(&weak, Some(Source::Reply), true);
    assert_eq!(window.count(), 0);
    notify(&weak, Some(Source::Receive), true);
    assert_eq!(window.count(), 1);
    notify(&weak, Some(Source::Ack), true);
    assert_eq!(window.count(), 1);
    window.begin_update();
    notify(&weak, Some(Source::Ack), true);
    assert_eq!(window.count(), 2);
}
