//! Native ownership, cancellation and authenticated session polling.
use crate::STOP;
use crate::text_delivery::connection::Endpoint;
use lanlink_core::subscriptions::Hub;
use std::io;
use std::sync::atomic::Ordering;

#[cfg(target_os = "linux")]
#[path = "platform/linux.rs"]
mod imp;
#[cfg(target_os = "windows")]
#[path = "platform/windows.rs"]
mod imp;

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
compile_error!("LanLink daemon currently supports Windows and Linux only");

pub use imp::{Instance, prepare};

impl Instance {
    pub(crate) fn take_hub(&mut self) -> Hub {
        std::mem::take(&mut self.hub)
    }

    pub(crate) fn poll_bound<'a>(
        &mut self,
        advance: impl FnOnce() -> io::Result<Endpoint<'a>>,
    ) -> io::Result<()> {
        if STOP.load(Ordering::Relaxed) {
            return Ok(());
        }
        self.probe_text();
        if STOP.load(Ordering::Relaxed) {
            return Ok(());
        }
        self.poll_sessions(None, Some(advance()?))
    }
}
