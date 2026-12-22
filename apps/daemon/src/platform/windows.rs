use crate::{STOP, control};
use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::io;
use std::mem::size_of;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

type Handle = *mut c_void;

const ERROR_IO_PENDING: i32 = 997;
const ERROR_IO_INCOMPLETE: i32 = 996;
const ERROR_PIPE_CONNECTED: i32 = 535;

// OVERLAPPED x64 ABI: ULONG_PTR, ULONG_PTR, union of offsets/pointer, HANDLE.
#[repr(C)]
struct Overlapped {
    internal: usize,
    internal_high: usize,
    offset: u32,
    offset_high: u32,
    event: Handle,
}

#[repr(C)]
struct SecurityAttributes {
    length: u32,
    descriptor: *mut c_void,
    inherit_handle: i32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> Handle;
    fn CreateEventW(
        attributes: *const c_void,
        manual: i32,
        initial: i32,
        name: *const u16,
    ) -> Handle;
    fn ReadFile(
        handle: Handle,
        buffer: *mut u8,
        count: u32,
        transferred: *mut u32,
        overlapped: *mut Overlapped,
    ) -> i32;
    fn WriteFile(
        handle: Handle,
        buffer: *const u8,
        count: u32,
        transferred: *mut u32,
        overlapped: *mut Overlapped,
    ) -> i32;
    fn ConnectNamedPipe(pipe: Handle, overlapped: *mut Overlapped) -> i32;
    fn DisconnectNamedPipe(pipe: Handle) -> i32;
    fn CancelIoEx(handle: Handle, overlapped: *mut Overlapped) -> i32;
    fn GetOverlappedResult(
        handle: Handle,
        overlapped: *mut Overlapped,
        transferred: *mut u32,
        wait: i32,
    ) -> i32;
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
    fn SetConsoleCtrlHandler(handler: extern "system" fn(u32) -> i32, add: i32) -> i32;
    fn CreateNamedPipeW(
        name: *const u16,
        open_mode: u32,
        pipe_mode: u32,
        max_instances: u32,
        out_size: u32,
        in_size: u32,
        timeout: u32,
        attributes: *const SecurityAttributes,
    ) -> Handle;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
    fn GetTokenInformation(
        token: Handle,
        class: u32,
        buffer: *mut c_void,
        length: u32,
        returned: *mut u32,
    ) -> i32;
    fn ConvertSidToStringSidW(sid: *const c_void, output: *mut *mut u16) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        sddl: *const u16,
        revision: u32,
        descriptor: *mut *mut c_void,
        size: *const u32,
    ) -> i32;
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

pub fn install_stop_handler() -> io::Result<()> {
    // SAFETY: static callback has the documented ABI and writes only an atomic.
    if unsafe { SetConsoleCtrlHandler(stop_handler, 1) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

struct LocalAllocation(*mut c_void);

impl Drop for LocalAllocation {
    fn drop(&mut self) {
        // SAFETY: the pointer is a successful LocalAlloc-family API result.
        unsafe { LocalFree(self.0) };
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn current_sid() -> io::Result<String> {
    let mut token = null_mut();
    // SAFETY: GetCurrentProcess returns a pseudo handle; OpenProcessToken
    // initializes an owned real handle in token on success (TOKEN_QUERY).
    if unsafe { OpenProcessToken(GetCurrentProcess(), 8, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let raw_token = token;
    // SAFETY: ownership is transferred exactly once after successful open.
    let _token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut length = 0;
    // SAFETY: a null/zero buffer queries required bytes for TokenUser.
    unsafe { GetTokenInformation(raw_token, 1, null_mut(), 0, &mut length) };
    if length < size_of::<usize>() as u32 || length > 65_536 {
        return Err(io::Error::other("invalid token size"));
    }
    // TOKEN_USER begins with a SID pointer. usize storage ensures native
    // alignment while the wrapper stays alive for SID conversion.
    let mut buffer = vec![0usize; (length as usize).div_ceil(size_of::<usize>())];
    let mut returned = 0;
    // SAFETY: buffer is aligned and has at least length writable bytes.
    if unsafe {
        GetTokenInformation(
            raw_token,
            1,
            buffer.as_mut_ptr().cast(),
            length,
            &mut returned,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    sid_string(buffer[0] as *const c_void)
}

// Caller supplies a valid SID obtained from a successful Windows API.
fn sid_string(sid: *const c_void) -> io::Result<String> {
    let mut sid_text = null_mut();
    // SAFETY: the caller retains the backing SID allocation.
    if unsafe { ConvertSidToStringSidW(sid, &mut sid_text) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let _allocation = LocalAllocation(sid_text.cast());
    let mut units = Vec::new();
    // Native conversion returns a NUL-terminated UTF-16 SID. Bound its
    // length defensively; a valid SID is much shorter than 184 code units.
    for index in 0..184 {
        // SAFETY: reading through the first NUL within the API's string.
        let unit = unsafe { *sid_text.add(index) };
        if unit == 0 {
            return String::from_utf16(&units).map_err(io::Error::other);
        }
        units.push(unit);
    }
    Err(io::Error::other("invalid SID length"))
}

// A single operation owns a stable heap OVERLAPPED and a manual-reset event.
// The pipe must outlive this operation. Drop drains any pending kernel I/O.
struct Operation {
    pipe: Handle,
    data: Box<UnsafeCell<Overlapped>>,
    _event: OwnedHandle,
    pending: bool,
}

impl Operation {
    fn new(pipe: Handle) -> io::Result<Self> {
        // SAFETY: unnamed manual-reset event, not inheritable, initially clear.
        let event = unsafe { CreateEventW(null(), 1, 0, null()) };
        if event.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            pipe,
            data: Box::new(UnsafeCell::new(Overlapped {
                internal: 0,
                internal_high: 0,
                offset: 0,
                offset_high: 0,
                event,
            })),
            // SAFETY: successful CreateEventW returns a unique handle.
            _event: unsafe { OwnedHandle::from_raw_handle(event) },
            pending: false,
        })
    }

    fn result(&mut self, wait: bool) -> io::Result<Option<u32>> {
        let mut transferred = 0;
        // SAFETY: pipe, stable OVERLAPPED and event remain live until completion.
        if unsafe {
            GetOverlappedResult(
                self.pipe,
                self.data.get(),
                &mut transferred,
                i32::from(wait),
            )
        } != 0
        {
            self.pending = false;
            return Ok(Some(transferred));
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_IO_INCOMPLETE) {
            return Ok(None);
        }
        self.pending = false;
        Err(error)
    }
}

impl Drop for Operation {
    fn drop(&mut self) {
        if self.pending {
            // SAFETY: operation is still allocated; cancellation can race with
            // normal completion, so always reap before releasing the memory.
            unsafe { CancelIoEx(self.pipe, self.data.get()) };
            // Local named-pipe cancellation is expected to complete promptly.
            // Do not free OVERLAPPED merely because a time budget expired.
            while matches!(self.result(true), Ok(None)) {}
        }
    }
}

fn transfer(
    handle: &OwnedHandle,
    buffer: &mut [u8],
    write: bool,
    stop: &AtomicBool,
    deadline: Instant,
) -> io::Result<usize> {
    if stop.load(Ordering::Relaxed) {
        return Err(io::Error::from(io::ErrorKind::Interrupted));
    }
    if Instant::now() >= deadline {
        return Err(io::Error::from(io::ErrorKind::TimedOut));
    }
    let count = u32::try_from(buffer.len()).map_err(io::Error::other)?;
    let mut operation = Operation::new(handle.as_raw_handle())?;
    // SAFETY: buffer and handle outlive operation; on every exit Drop waits
    // for cancellation completion before the borrowed buffer can be reused.
    let result = unsafe {
        if write {
            WriteFile(
                operation.pipe,
                buffer.as_ptr(),
                count,
                null_mut(),
                operation.data.get(),
            )
        } else {
            ReadFile(
                operation.pipe,
                buffer.as_mut_ptr(),
                count,
                null_mut(),
                operation.data.get(),
            )
        }
    };
    if result == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_IO_PENDING) {
            return Err(error);
        }
        operation.pending = true;
    }
    loop {
        if let Some(count) = operation.result(false)? {
            return Ok(count as usize);
        }
        if stop.load(Ordering::Relaxed) {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        if Instant::now() >= deadline {
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        thread::sleep(Duration::from_millis(5));
    }
}

pub struct Instance {
    // Drop order matters: drain pending accept before closing the pipe handle.
    pending: Option<Operation>,
    pipe: OwnedHandle,
}

impl Instance {
    pub fn acquire(namespace: &str) -> io::Result<Self> {
        let sid = current_sid()?;
        let name = wide(&format!(r"\\.\pipe\lanlink-{namespace}-{sid}"));
        let sddl = wide(&format!("O:{sid}D:P(D;;GA;;;NU)(A;;GA;;;{sid})"));
        let mut descriptor = null_mut();
        // SAFETY: terminated SDDL is valid during call; output is LocalFree-owned.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                1,
                &mut descriptor,
                null(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let _allocation = LocalAllocation(descriptor);
        let attributes = SecurityAttributes {
            length: size_of::<SecurityAttributes>() as u32,
            descriptor,
            inherit_handle: 0,
        };
        // SAFETY: terminated local name and fully initialized security descriptor
        // remain alive; duplex | FIRST_PIPE_INSTANCE | OVERLAPPED, byte mode | REJECT_REMOTE.
        // Two allowed instances isolate first-instance exclusivity from capacity.
        let pipe = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                0x4008_0003,
                8,
                2,
                4096,
                4096,
                1000,
                &attributes,
            )
        };
        if pipe as isize == -1 {
            let error = io::Error::last_os_error();
            // Access denied can also mean a hostile/pre-existing endpoint.
            // Do not assert a live daemon; refuse ownership in either case.
            if matches!(error.raw_os_error(), Some(5 | 231)) {
                return Err(io::Error::from(io::ErrorKind::AddrInUse));
            }
            return Err(error);
        }
        // SAFETY: successful CreateNamedPipeW returns a uniquely owned handle.
        Ok(Self {
            pending: None,
            pipe: unsafe { OwnedHandle::from_raw_handle(pipe) },
        })
    }

    // A connection can complete before ConnectNamedPipe is called, or the
    // peer can close during accept. Keep the first instance for the lifetime.
    fn accept(&mut self) -> io::Result<bool> {
        if let Some(operation) = &mut self.pending {
            match operation.result(false) {
                Ok(None) => return Ok(false),
                Ok(Some(_)) => {
                    self.pending = None;
                    return Ok(true);
                }
                Err(error) => {
                    self.pending = None;
                    if matches!(error.raw_os_error(), Some(109 | 232 | 233)) {
                        self.disconnect()?;
                        return Ok(false);
                    }
                    return Err(error);
                }
            }
        }
        let mut operation = Operation::new(self.pipe.as_raw_handle())?;
        // SAFETY: overlapped pipe and stable operation with live manual-reset event.
        if unsafe { ConnectNamedPipe(operation.pipe, operation.data.get()) } != 0 {
            return Ok(true);
        }
        let error = io::Error::last_os_error();
        match error.raw_os_error() {
            Some(ERROR_IO_PENDING) => {
                operation.pending = true;
                self.pending = Some(operation);
                Ok(false)
            }
            Some(ERROR_PIPE_CONNECTED) => Ok(true),
            Some(109 | 232 | 233) => {
                self.disconnect()?;
                Ok(false)
            }
            _ => Err(error),
        }
    }

    fn disconnect(&self) -> io::Result<()> {
        // SAFETY: no pending operations on this connection; the handle is live.
        if unsafe { DisconnectNamedPipe(self.pipe.as_raw_handle()) } == 0 {
            let error = io::Error::last_os_error();
            if !matches!(error.raw_os_error(), Some(109 | 232 | 233)) {
                return Err(error);
            }
        }
        Ok(())
    }

    // Native protected DACL and remote rejection authorize the client.
    pub fn poll(&mut self) -> io::Result<()> {
        if self.accept()? {
            let result = control::serve(|buffer, write, deadline| {
                transfer(&self.pipe, buffer, write, &STOP, deadline)
            });
            self.disconnect()?;
            if matches!(result, Ok(true)) {
                STOP.store(true, Ordering::Relaxed);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "windows_tests.rs"]
mod tests;
