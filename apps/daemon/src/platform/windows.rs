use crate::{STOP, control};
use lanlink_ipc::windows::PipeServer;
use std::io;
use std::sync::atomic::Ordering;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetConsoleCtrlHandler(handler: extern "system" fn(u32) -> i32, add: i32) -> i32;
}

extern "system" fn stop_handler(event: u32) -> i32 {
    // CTRL_C_EVENT / CTRL_BREAK_EVENT. Other console events retain default
    // OS processing; forced close is recovered by kernel handle release.
    if event == 0 || event == 1 {
        STOP.store(true, Ordering::Relaxed);
        return 1;
    }
    0
}

pub fn prepare(background: bool) -> io::Result<()> {
    // CLI launches background mode with DETACHED_PROCESS; cancellation is IPC.
    if background {
        return Ok(());
    }
    // SAFETY: static callback has the documented ABI and writes only an atomic.
    if unsafe { SetConsoleCtrlHandler(stop_handler, 1) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub struct Instance(PipeServer);

impl Instance {
    pub fn acquire(namespace: &str) -> io::Result<Self> {
        PipeServer::acquire(namespace).map(Self)
    }

    pub fn poll(&mut self) -> io::Result<()> {
        if self.0.accept()? {
            let result = control::serve(|buffer, write, deadline| {
                self.0.transfer(buffer, write, &STOP, deadline)
            });
            self.0.disconnect()?;
            if matches!(result, Ok(true)) {
                STOP.store(true, Ordering::Relaxed);
            }
        }
        Ok(())
    }
}
