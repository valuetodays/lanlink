//! Real Win32 byte-stream fixtures.
use super::*;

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

fn client(namespace: &str) -> io::Result<OwnedHandle> {
    let sid = current_sid()?;
    let name = wide(&format!(r"\\.\pipe\lanlink-{namespace}-{sid}"));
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
    let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
    verify_owner(&handle, &sid)?;
    Ok(handle)
}

fn namespace(case: &str) -> String {
    format!("test-{}-{case}", std::process::id())
}

fn connected(case: &str) -> (Instance, OwnedHandle) {
    let name = namespace(case);
    let mut instance = Instance::acquire(&name).unwrap();
    assert!(!instance.accept().unwrap());
    let client = client(&name).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while !instance.accept().unwrap() {
        assert!(Instant::now() < deadline, "accept deadline exceeded");
        thread::sleep(Duration::from_millis(5));
    }
    (instance, client)
}

#[test]
fn native_roundtrip_and_owner_verification() {
    let (server, client) = connected("exchange");
    assert_eq!(
        verify_owner(&client, "not-current-owner")
            .unwrap_err()
            .kind(),
        io::ErrorKind::PermissionDenied
    );
    let stop = AtomicBool::new(false);
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut sent = *b"ping";
    let mut received = [0; 4];
    assert_eq!(
        transfer(&client, &mut sent, true, &stop, deadline).unwrap(),
        4
    );
    assert_eq!(
        transfer(&server.pipe, &mut received, false, &stop, deadline).unwrap(),
        4
    );
    assert_eq!(received, sent);
    let mut reply = *b"pong";
    assert_eq!(
        transfer(&server.pipe, &mut reply, true, &stop, deadline).unwrap(),
        4
    );
    assert_eq!(
        transfer(&client, &mut received, false, &stop, deadline).unwrap(),
        4
    );
    assert_eq!(received, reply);
    drop(client);
    server.disconnect().unwrap();
}

#[test]
fn pending_accept_is_cancelled_on_drop() {
    let name = namespace("cancel-accept");
    let mut instance = Instance::acquire(&name).unwrap();
    assert!(!instance.accept().unwrap());
    assert!(instance.pending.is_some());
    let start = Instant::now();
    drop(instance);
    assert!(start.elapsed() < Duration::from_secs(3));
    let _recovered = Instance::acquire(&name).unwrap();
}

#[test]
fn pending_read_times_out_and_cancels_without_poisoning_pipe() {
    let (server, client) = connected("cancel-read");
    let stop = AtomicBool::new(false);
    let mut buffer = [0; 4];
    let start = Instant::now();
    let deadline = start + Duration::from_millis(100);
    assert_eq!(
        transfer(&server.pipe, &mut buffer, false, &stop, deadline)
            .unwrap_err()
            .kind(),
        io::ErrorKind::TimedOut
    );
    assert!(start.elapsed() < Duration::from_secs(3));

    thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(Duration::from_millis(50));
            stop.store(true, Ordering::Relaxed);
        });
        assert_eq!(
            transfer(
                &server.pipe,
                &mut buffer,
                false,
                &stop,
                Instant::now() + Duration::from_secs(3)
            )
            .unwrap_err()
            .kind(),
            io::ErrorKind::Interrupted
        );
    });
    stop.store(false, Ordering::Relaxed);
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut sent = *b"next";
    assert_eq!(
        transfer(&client, &mut sent, true, &stop, deadline).unwrap(),
        4
    );
    assert_eq!(
        transfer(&server.pipe, &mut buffer, false, &stop, deadline).unwrap(),
        4
    );
    assert_eq!(buffer, sent);
}
