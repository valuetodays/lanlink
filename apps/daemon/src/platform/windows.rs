use crate::STOP;
use std::ffi::c_void;
use std::io;
use std::mem::size_of;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering;

type Handle = *mut c_void;

#[repr(C)]
struct SecurityAttributes {
    length: u32,
    descriptor: *mut c_void,
    inherit_handle: i32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> Handle;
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
    let mut sid_text = null_mut();
    // SAFETY: first field of TOKEN_USER is PSID, valid while buffer lives.
    if unsafe { ConvertSidToStringSidW(buffer[0] as *const c_void, &mut sid_text) } == 0 {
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

pub struct Instance {
    // First named-pipe instance is held for the full lifecycle. No accept
    // or read/write in .02A, and the OS removes it when the process dies.
    _pipe: OwnedHandle,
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
        // remain alive; duplex | FIRST_PIPE_INSTANCE, byte mode | REJECT_REMOTE.
        // Two allowed instances isolate first-instance exclusivity from capacity.
        let pipe = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                0x0008_0003,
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
            _pipe: unsafe { OwnedHandle::from_raw_handle(pipe) },
        })
    }

    // Windows transport polling is added in P01.02B2.
    pub fn poll(&self) -> io::Result<()> {
        Ok(())
    }
}
