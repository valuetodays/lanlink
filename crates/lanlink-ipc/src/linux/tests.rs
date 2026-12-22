use super::*;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
use std::os::unix::net::UnixListener;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static SEQUENCE: AtomicUsize = AtomicUsize::new(0);
        let path = PathBuf::from(format!(
            "/tmp/lanlink-client-test-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        Self(path)
    }

    fn socket(&self) -> PathBuf {
        self.0.join("v1.sock")
    }

    fn bind(&self) -> UnixListener {
        let listener = UnixListener::bind(self.socket()).unwrap();
        fs::set_permissions(self.socket(), fs::Permissions::from_mode(0o600)).unwrap();
        listener
    }

    fn connect(&self) -> Result<UnixStream, ErrorCode> {
        connect_endpoint(&self.0, effective_uid(), Instant::now() + CONNECT_BUDGET)
            .map_err(connect_error)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn missing_stale_and_unsafe_endpoints_are_not_modified() {
    let fixture = Fixture::new();
    assert_eq!(fixture.connect().unwrap_err(), ErrorCode::NotRunning);
    fs::write(fixture.socket(), b"fixture").unwrap();
    assert_eq!(fixture.connect().unwrap_err(), ErrorCode::AccessDenied);
    assert_eq!(fs::read(fixture.socket()).unwrap(), b"fixture");
    fs::remove_file(fixture.socket()).unwrap();
    symlink("/dev/null", fixture.socket()).unwrap();
    assert_eq!(fixture.connect().unwrap_err(), ErrorCode::AccessDenied);
    assert!(
        fs::symlink_metadata(fixture.socket())
            .unwrap()
            .file_type()
            .is_symlink()
    );
    fs::remove_file(fixture.socket()).unwrap();

    let listener = fixture.bind();
    fs::set_permissions(fixture.socket(), fs::Permissions::from_mode(0o666)).unwrap();
    assert_eq!(fixture.connect().unwrap_err(), ErrorCode::AccessDenied);
    fs::set_permissions(fixture.socket(), fs::Permissions::from_mode(0o600)).unwrap();
    fs::set_permissions(&fixture.0, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(fixture.connect().unwrap_err(), ErrorCode::AccessDenied);
    fs::set_permissions(&fixture.0, fs::Permissions::from_mode(0o700)).unwrap();
    drop(listener);
    assert_eq!(fixture.connect().unwrap_err(), ErrorCode::NotRunning);
    assert!(fixture.socket().exists());
}

#[test]
fn native_peer_is_checked_on_connected_socket() {
    let fixture = Fixture::new();
    let _listener = fixture.bind();
    let stream = fixture.connect().unwrap();
    verify_peer(&stream, effective_uid()).unwrap();
    assert_eq!(
        verify_peer(&stream, effective_uid() ^ 1).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
}

fn response(payload: &[u8], method: Method) -> Result<State, ErrorCode> {
    let (client, mut server) = UnixStream::pair().unwrap();
    client.set_nonblocking(true).unwrap();
    server
        .write_all(&(payload.len() as u32).to_be_bytes())
        .unwrap();
    server.write_all(payload).unwrap();
    let request = ipc::encode_request("r", method.as_str()).unwrap();
    exchange(
        client,
        method,
        "r",
        &request,
        Instant::now() + FRAME_BUDGET,
    )
}

#[test]
fn rejects_wrong_state_identifier_and_version_and_propagates_error() {
    let running = ipc::encode_response("r", Outcome::Success(State::Running)).unwrap();
    assert_eq!(response(&running, Method::Status), Ok(State::Running));
    assert_eq!(
        response(&running, Method::Stop),
        Err(ErrorCode::InvalidFrame)
    );
    let other = ipc::encode_response("other", Outcome::Success(State::Running)).unwrap();
    assert_eq!(
        response(&other, Method::Status),
        Err(ErrorCode::InvalidFrame)
    );
    let error = ipc::encode_response("r", Outcome::Failure(ErrorCode::ResourceLimit)).unwrap();
    assert_eq!(
        response(&error, Method::Status),
        Err(ErrorCode::ResourceLimit)
    );
    let version = br#"{"v":2,"kind":"response","request_id":"r","ok":true,"result":{"state":"running"}}"#;
    assert_eq!(
        response(version, Method::Status),
        Err(ErrorCode::UnsupportedVersion)
    );
}

#[test]
fn silent_peer_times_out_and_truncated_peer_is_invalid() {
    let (client, mut server) = UnixStream::pair().unwrap();
    client.set_nonblocking(true).unwrap();
    let request = ipc::encode_request("r", "status").unwrap();
    let start = Instant::now();
    assert_eq!(
        exchange(
            client,
            Method::Status,
            "r",
            &request,
            start + FRAME_BUDGET
        ),
        Err(ErrorCode::Timeout)
    );
    assert!(start.elapsed() >= FRAME_BUDGET);
    assert!(start.elapsed() < FRAME_BUDGET + Duration::from_secs(3));
    // A distinct connection to a peer that closes its write side mid-frame.
    let (client, other) = UnixStream::pair().unwrap();
    client.set_nonblocking(true).unwrap();
    let mut other = other;
    other.write_all(&[0, 0, 0, 5, b'x']).unwrap();
    other.shutdown(std::net::Shutdown::Write).unwrap();
    assert_eq!(
        exchange(
            client,
            Method::Status,
            "r",
            &request,
            Instant::now() + FRAME_BUDGET
        ),
        Err(ErrorCode::InvalidFrame)
    );
    // The timed-out connection sent exactly one request.
    let mut head = [0; 4];
    server.read_exact(&mut head).unwrap();
    assert_eq!(u32::from_be_bytes(head) as usize, request.len());
    let mut body = vec![0; request.len()];
    server.read_exact(&mut body).unwrap();
    assert_eq!(body, request);
    assert_eq!(server.read(&mut head).unwrap(), 0);
}

#[test]
fn invalid_request_is_rejected_before_connection() {
    assert_eq!(
        crate::request(Method::Status, ""),
        Err(ErrorCode::InvalidFrame)
    );
}

#[test]
fn full_backlog_uses_connection_budget() {
    unsafe extern "C" {
        fn listen(fd: i32, backlog: i32) -> i32;
    }
    let fixture = Fixture::new();
    let listener = fixture.bind();
    // SAFETY: valid listener fd, intentionally reduce the test-only backlog.
    assert_eq!(unsafe { listen(listener.as_raw_fd(), 0) }, 0);
    let _queued = fixture.connect().unwrap();
    let start = Instant::now();
    assert_eq!(fixture.connect().unwrap_err(), ErrorCode::Timeout);
    assert!(start.elapsed() >= CONNECT_BUDGET);
    assert!(start.elapsed() < CONNECT_BUDGET + Duration::from_secs(3));
}
