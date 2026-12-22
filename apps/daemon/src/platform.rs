//! OS-specific ownership and console cancellation. No IPC requests in .02A.
#[cfg(target_os = "linux")]
#[path = "platform/linux.rs"]
mod imp;
#[cfg(target_os = "windows")]
#[path = "platform/windows.rs"]
mod imp;

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
compile_error!("LanLink daemon currently supports Windows and Linux only");

pub use imp::{Instance, install_stop_handler};
