//! Native background launch with no inherited handles, including CLI pipes.
use std::ffi::c_void;
use std::io;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};

type Handle = *mut c_void;

#[repr(C)]
struct StartupInfo {
    cb: u32,
    reserved: *mut u16,
    desktop: *mut u16,
    title: *mut u16,
    x: u32,
    y: u32,
    x_size: u32,
    y_size: u32,
    x_count_chars: u32,
    y_count_chars: u32,
    fill_attribute: u32,
    flags: u32,
    show_window: u16,
    reserved2_size: u16,
    reserved2: *mut u8,
    stdin: Handle,
    stdout: Handle,
    stderr: Handle,
}

#[repr(C)]
struct ProcessInformation {
    process: Handle,
    thread: Handle,
    process_id: u32,
    thread_id: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateProcessW(
        application: *const u16,
        command: *mut u16,
        process_attributes: *const c_void,
        thread_attributes: *const c_void,
        inherit_handles: i32,
        flags: u32,
        environment: *const c_void,
        directory: *const u16,
        startup: *mut StartupInfo,
        information: *mut ProcessInformation,
    ) -> i32;
    fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
    fn TerminateProcess(handle: Handle, exit_code: u32) -> i32;
}

// Only owns the process returned by CreateProcessW; never opens another PID.
pub struct BackgroundChild(OwnedHandle);

impl BackgroundChild {
    pub fn spawn(path: &Path) -> io::Result<Self> {
        if !path.is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut application: Vec<u16> = path.as_os_str().encode_wide().collect();
        if application.contains(&0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        application.push(0);
        // lpApplicationName selects the exact executable. argv[0] is a fixed
        // label, and the only argument is internal background mode.
        let mut command: Vec<u16> = "lanlink-daemon.exe --background"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: both C structs contain only integer and raw pointer fields;
        // all-zero is valid, with cb set to the native STARTUPINFOW size.
        let mut startup: StartupInfo = unsafe { std::mem::zeroed() };
        startup.cb = size_of::<StartupInfo>() as u32;
        let mut information: ProcessInformation = unsafe { std::mem::zeroed() };
        const DETACHED_PROCESS: u32 = 0x00000008;
        // SAFETY: terminated UTF-16 application and writable command buffers
        // remain live during the call. No inherited handles or console; the
        // environment and current directory inherit from this same-user CLI.
        if unsafe {
            CreateProcessW(
                application.as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                0,
                DETACHED_PROCESS,
                null(),
                null(),
                &mut startup,
                &mut information,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: successful creation returns two distinct owned handles.
        let _thread = unsafe { OwnedHandle::from_raw_handle(information.thread) };
        // SAFETY: the process handle is independently owned.
        let process = unsafe { OwnedHandle::from_raw_handle(information.process) };
        Ok(Self(process))
    }

    pub fn exited(&mut self) -> io::Result<bool> {
        // SAFETY: live owned process handle, zero-duration nonblocking wait.
        match unsafe { WaitForSingleObject(self.0.as_raw_handle(), 0) } {
            0 => Ok(true),
            258 => Ok(false),
            _ => Err(io::Error::last_os_error()),
        }
    }

    pub fn terminate(&mut self) {
        // SAFETY: only the live owned process handle from this launch.
        if unsafe { TerminateProcess(self.0.as_raw_handle(), 1) } != 0 {
            // SAFETY: bounded wait on that same process handle.
            unsafe { WaitForSingleObject(self.0.as_raw_handle(), 1000) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_layout_and_relative_path_rejection() {
        assert_eq!(size_of::<StartupInfo>(), 104);
        assert_eq!(size_of::<ProcessInformation>(), 24);
        assert!(BackgroundChild::spawn(Path::new("lanlink-daemon.exe")).is_err());
    }
}
