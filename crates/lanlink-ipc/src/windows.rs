//! Windows x64 named pipe transport shared by client and daemon.
pub mod packet_state;
use crate::{Method, exchange, protocol_error};
use lanlink_core::ipc::{self, CONNECT_BUDGET, ErrorCode, FRAME_BUDGET, State};
use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::io;
use std::mem::size_of;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

mod background;
pub use background::BackgroundChild;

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

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        security: *const c_void,
        creation: u32,
        flags: u32,
        template: Handle,
    ) -> Handle;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn GetSecurityInfo(
        handle: Handle,
        object_type: i32,
        info: u32,
        owner: *mut *mut c_void,
        group: *mut *mut c_void,
        dacl: *mut *mut c_void,
        sacl: *mut *mut c_void,
        descriptor: *mut *mut c_void,
    ) -> u32;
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
    transfer_until(handle, buffer, write, stop, Some(deadline))
}

fn transfer_until(
    handle: &OwnedHandle,
    buffer: &mut [u8],
    write: bool,
    stop: &AtomicBool,
    deadline: Option<Instant>,
) -> io::Result<usize> {
    if stop.load(Ordering::Relaxed) {
        return Err(io::Error::from(io::ErrorKind::Interrupted));
    }
    if deadline.is_some_and(|end| Instant::now() >= end) {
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
        if deadline.is_some_and(|end| Instant::now() >= end) {
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        thread::sleep(Duration::from_millis(5));
    }
}

// Pending kernel I/O owns its backing buffer. The operation is dropped
// (cancelled and reaped) before the buffer, and before the pipe handle.
struct BufferedOperation {
    operation: Operation,
    bytes: Vec<u8>,
}

impl BufferedOperation {
    fn start(pipe: Handle, mut bytes: Vec<u8>, write: bool) -> io::Result<Self> {
        let count = u32::try_from(bytes.len()).map_err(io::Error::other)?;
        let mut operation = Operation::new(pipe)?;
        // SAFETY: the Vec allocation is not accessed/reallocated until the
        // operation completes; field drop order drains I/O before freeing it.
        let result = unsafe {
            if write {
                WriteFile(
                    pipe,
                    bytes.as_ptr(),
                    count,
                    null_mut(),
                    operation.data.get(),
                )
            } else {
                ReadFile(
                    pipe,
                    bytes.as_mut_ptr(),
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
        Ok(Self { operation, bytes })
    }
}

pub struct PipeServer {
    // Drop order matters: drain pending accept before closing the pipe handle.
    pending: Option<Operation>,
    read: Option<BufferedOperation>,
    write: Option<BufferedOperation>,
    pipe: OwnedHandle,
    name: Vec<u16>,
    sid: String,
}

impl PipeServer {
    pub fn acquire(namespace: &str) -> io::Result<Self> {
        let sid = current_sid()?;
        let name = pipe_name(namespace, &sid);
        Self::create(name, sid, true)
    }

    /// Create another instance of exactly the endpoint already owned by self.
    pub fn additional(&self) -> io::Result<Self> {
        Self::create(self.name.clone(), self.sid.clone(), false)
    }

    fn create(name: Vec<u16>, sid: String, first: bool) -> io::Result<Self> {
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
        // All instances use the same maximum; first instance alone requests exclusivity.
        let pipe = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                if first { 0x4008_0003 } else { 0x4000_0003 },
                8,
                32,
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
            if first && matches!(error.raw_os_error(), Some(5 | 231)) {
                return Err(io::Error::from(io::ErrorKind::AddrInUse));
            }
            return Err(error);
        }
        // SAFETY: successful CreateNamedPipeW returns a uniquely owned handle.
        Ok(Self {
            pending: None,
            read: None,
            write: None,
            pipe: unsafe { OwnedHandle::from_raw_handle(pipe) },
            name,
            sid,
        })
    }

    // A connection can complete before ConnectNamedPipe is called, or the
    // peer can close during accept. Keep the first instance for the lifetime.
    pub fn accept(&mut self) -> io::Result<bool> {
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

    /// Poll one read without blocking; the pending buffer is internally owned.
    pub fn poll_read(&mut self, buffer: &mut [u8]) -> io::Result<Option<usize>> {
        if self.read.is_none() {
            self.read = Some(BufferedOperation::start(
                self.pipe.as_raw_handle(),
                vec![0; buffer.len()],
                false,
            )?);
        }
        let operation = self
            .read
            .as_mut()
            .ok_or_else(|| io::Error::other("missing read"))?;
        let Some(count) = operation.operation.result(false)? else {
            return Ok(None);
        };
        let count = count as usize;
        if count > buffer.len() || count > operation.bytes.len() {
            return Err(io::Error::other("invalid read completion"));
        }
        buffer[..count].copy_from_slice(&operation.bytes[..count]);
        self.read = None;
        Ok(Some(count))
    }

    /// Poll one write; callers retain the same logical fragment until completion.
    pub fn poll_write(&mut self, buffer: &[u8]) -> io::Result<Option<usize>> {
        if self.write.is_none() {
            self.write = Some(BufferedOperation::start(
                self.pipe.as_raw_handle(),
                buffer.to_vec(),
                true,
            )?);
        }
        let operation = self
            .write
            .as_mut()
            .ok_or_else(|| io::Error::other("missing write"))?;
        let Some(count) = operation.operation.result(false)? else {
            return Ok(None);
        };
        let count = count as usize;
        if count > buffer.len() || count > operation.bytes.len() {
            return Err(io::Error::other("invalid write completion"));
        }
        self.write = None;
        Ok(Some(count))
    }

    /// Drain pending operations before disconnecting and reusing an instance.
    pub fn reset(&mut self) -> io::Result<()> {
        self.read = None;
        self.write = None;
        self.disconnect()
    }

    pub fn disconnect(&self) -> io::Result<()> {
        if self.pending.is_some() || self.read.is_some() || self.write.is_some() {
            return Err(io::Error::other("pending pipe operation"));
        }
        // SAFETY: no pending accept; the handle is live.
        if unsafe { DisconnectNamedPipe(self.pipe.as_raw_handle()) } == 0 {
            let error = io::Error::last_os_error();
            if !matches!(error.raw_os_error(), Some(109 | 232 | 233)) {
                return Err(error);
            }
        }
        Ok(())
    }

    /// Transfer a fragment on the connected server instance.
    pub fn transfer(
        &self,
        buffer: &mut [u8],
        write: bool,
        stop: &AtomicBool,
        deadline: Instant,
    ) -> io::Result<usize> {
        transfer(&self.pipe, buffer, write, stop, deadline)
    }
}

fn pipe_name(namespace: &str, sid: &str) -> Vec<u16> {
    wide(&format!(r"\\.\pipe\lanlink-{namespace}-{sid}"))
}

fn verify_owner(handle: &OwnedHandle, expected: &str) -> io::Result<()> {
    let mut owner = null_mut();
    let mut descriptor = null_mut();
    // SAFETY: handle is live and requested READ_CONTROL. Returned owner
    // points inside the LocalFree-owned descriptor (SE_FILE_OBJECT, OWNER).
    let result = unsafe {
        GetSecurityInfo(
            handle.as_raw_handle(),
            1,
            1,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        )
    };
    if result != 0 {
        return Err(io::Error::from_raw_os_error(result as i32));
    }
    let _allocation = LocalAllocation(descriptor);
    if owner.is_null() || sid_string(owner)? != expected {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    Ok(())
}

fn open_client(name: &[u16]) -> io::Result<OwnedHandle> {
    // SAFETY: local NUL-terminated name, minimal FILE_READ/WRITE_DATA,
    // READ_CONTROL, SYNCHRONIZE; OPEN_EXISTING; OVERLAPPED and SQOS
    // IDENTIFICATION (not GENERIC_WRITE and not impersonation).
    let raw = unsafe {
        CreateFileW(
            name.as_ptr(),
            0x0012_0003,
            0,
            null(),
            3,
            0x4011_0000,
            null_mut(),
        )
    };
    if raw as isize == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: CreateFileW returned an owned handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}

// CreateFileW returns ERROR_PIPE_BUSY rather than waiting for a free local
// pipe instance. Retry only this condition, with one absolute deadline.
fn connect_endpoint(name: &[u16], expected: &str, deadline: Instant) -> io::Result<OwnedHandle> {
    loop {
        if Instant::now() >= deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        match open_client(name) {
            Ok(handle) => {
                // Verify the owner of this very handle before writing any bytes.
                verify_owner(&handle, expected)
                    .map_err(|_| io::Error::from(io::ErrorKind::PermissionDenied))?;
                if Instant::now() >= deadline {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                return Ok(handle);
            }
            Err(error) if error.raw_os_error() == Some(231) => {
                thread::sleep(
                    deadline
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_millis(5)),
                );
            }
            Err(error) => return Err(error),
        }
    }
}

fn connect_error(error: io::Error) -> ErrorCode {
    match error.kind() {
        io::ErrorKind::NotFound => ErrorCode::NotRunning,
        io::ErrorKind::PermissionDenied => ErrorCode::AccessDenied,
        io::ErrorKind::TimedOut => ErrorCode::Timeout,
        _ => ErrorCode::Internal,
    }
}

pub(crate) type Connection = OwnedHandle;

pub(crate) fn subscription_connect(deadline: Instant) -> Result<Connection, ErrorCode> {
    let sid = current_sid().map_err(|_| ErrorCode::AccessDenied)?;
    connect_endpoint(&pipe_name("v1", &sid), &sid, deadline).map_err(connect_error)
}

#[cfg(feature = "native-test-fixture")]
pub(crate) fn fixture_connect(namespace: &str, deadline: Instant) -> Result<Connection, ErrorCode> {
    let sid = current_sid().map_err(|_| ErrorCode::AccessDenied)?;
    connect_endpoint(&pipe_name(namespace, &sid), &sid, deadline).map_err(connect_error)
}

pub(crate) fn subscription_transfer(
    handle: &mut Connection,
    buffer: &mut [u8],
    write: bool,
    stop: &AtomicBool,
    deadline: Option<Instant>,
) -> io::Result<usize> {
    transfer_until(handle, buffer, write, stop, deadline).map_err(|error| {
        match error.raw_os_error() {
            Some(109 | 232 | 233) => io::ErrorKind::BrokenPipe.into(),
            Some(234) => io::ErrorKind::InvalidData.into(),
            _ => error,
        }
    })
}

fn exchange_client(
    handle: OwnedHandle,
    method: Method,
    request_id: &str,
    payload: &[u8],
    deadline: Instant,
) -> Result<State, ErrorCode> {
    let stop = AtomicBool::new(false);
    exchange(
        method,
        request_id,
        payload,
        deadline,
        |buffer, write, deadline| {
            transfer(&handle, buffer, write, &stop, deadline).map_err(|error| {
                // Broken/disconnected pipe before a complete frame is not evidence
                // of protocol incompatibility, and never triggers a request retry.
                match error.raw_os_error() {
                    Some(109 | 232 | 233) => io::ErrorKind::BrokenPipe.into(),
                    Some(234) => io::ErrorKind::InvalidData.into(),
                    _ => error,
                }
            })
        },
    )
}

pub(crate) fn request(
    method: Method,
    request_id: &str,
    outer: Instant,
) -> Result<State, ErrorCode> {
    let payload = ipc::encode_request(request_id, method.as_str()).map_err(protocol_error)?;
    let deadline = (Instant::now() + CONNECT_BUDGET).min(outer);
    if Instant::now() >= deadline {
        return Err(ErrorCode::Timeout);
    }
    let sid = current_sid().map_err(|_| ErrorCode::AccessDenied)?;
    let name = pipe_name("v1", &sid);
    let handle = connect_endpoint(&name, &sid, deadline).map_err(connect_error)?;
    exchange_client(
        handle,
        method,
        request_id,
        &payload,
        (Instant::now() + FRAME_BUDGET).min(outer),
    )
}

#[cfg(test)]
mod tests;
