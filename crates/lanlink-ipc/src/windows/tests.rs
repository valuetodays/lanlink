//! Real Win32 byte-stream fixtures.
use super::*;
use lanlink_core::ipc::Outcome;

fn client(namespace: &str) -> io::Result<OwnedHandle> {
    let sid = current_sid()?;
    connect_endpoint(
        &pipe_name(namespace, &sid),
        &sid,
        Instant::now() + CONNECT_BUDGET,
    )
}

fn namespace(case: &str) -> String {
    format!("test-{}-{case}", std::process::id())
}

fn connected(case: &str) -> (PipeServer, OwnedHandle) {
    let name = namespace(case);
    let mut instance = PipeServer::acquire(&name).unwrap();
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
    let mut instance = PipeServer::acquire(&name).unwrap();
    assert!(!instance.accept().unwrap());
    assert!(instance.pending.is_some());
    let start = Instant::now();
    drop(instance);
    assert!(start.elapsed() < Duration::from_secs(3));
    let _recovered = PipeServer::acquire(&name).unwrap();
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

#[test]
fn absent_endpoint_and_invalid_request() {
    let sid = current_sid().unwrap();
    let name = pipe_name(&namespace("absent"), &sid);
    let result = connect_endpoint(&name, &sid, Instant::now() + CONNECT_BUDGET);
    assert_eq!(connect_error(result.unwrap_err()), ErrorCode::NotRunning);
    assert_eq!(
        crate::request(Method::Status, ""),
        Err(ErrorCode::InvalidFrame)
    );
}

#[test]
fn connection_rejects_unexpected_owner_before_io() {
    let case = namespace("wrong-owner");
    let mut server = PipeServer::acquire(&case).unwrap();
    assert!(!server.accept().unwrap());
    let sid = current_sid().unwrap();
    let name = pipe_name(&case, &sid);
    let result = connect_endpoint(&name, "S-1-5-7", Instant::now() + CONNECT_BUDGET);
    assert_eq!(connect_error(result.unwrap_err()), ErrorCode::AccessDenied);
}

#[test]
fn busy_pipe_uses_connection_budget() {
    let (_server, _first) = connected("busy");
    let start = Instant::now();
    let result = client(&namespace("busy"));
    assert_eq!(connect_error(result.unwrap_err()), ErrorCode::Timeout);
    assert!(start.elapsed() >= CONNECT_BUDGET);
    assert!(start.elapsed() < CONNECT_BUDGET + Duration::from_secs(3));
}

#[test]
fn silent_peer_uses_exchange_budget() {
    let (_server, client) = connected("silent");
    let payload = ipc::encode_request("r", "status").unwrap();
    let start = Instant::now();
    assert_eq!(
        exchange_client(client, Method::Status, "r", &payload, start + FRAME_BUDGET),
        Err(ErrorCode::Timeout)
    );
    assert!(start.elapsed() >= FRAME_BUDGET);
    assert!(start.elapsed() < FRAME_BUDGET + Duration::from_secs(3));
}

fn fixture_response(case: &str, method: Method, response: &[u8]) -> Result<State, ErrorCode> {
    let (server, client) = connected(case);
    let stop = AtomicBool::new(false);
    ipc::write_frame(
        &mut |buffer, write, deadline| server.transfer(buffer, write, &stop, deadline),
        response,
        Instant::now() + FRAME_BUDGET,
    )
    .unwrap();
    let payload = ipc::encode_request("r", method.as_str()).unwrap();
    exchange_client(client, method, "r", &payload, Instant::now() + FRAME_BUDGET)
}

#[test]
fn response_state_id_version_and_error_codes() {
    let running = ipc::encode_response("r", Outcome::Success(State::Running)).unwrap();
    assert_eq!(
        fixture_response("running", Method::Status, &running),
        Ok(State::Running)
    );
    assert_eq!(
        fixture_response("wrong-state", Method::Stop, &running),
        Err(ErrorCode::InvalidFrame)
    );
    let other = ipc::encode_response("other", Outcome::Success(State::Running)).unwrap();
    assert_eq!(
        fixture_response("wrong-id", Method::Status, &other),
        Err(ErrorCode::InvalidFrame)
    );
    let error = ipc::encode_response("r", Outcome::Failure(ErrorCode::ResourceLimit)).unwrap();
    assert_eq!(
        fixture_response("error", Method::Status, &error),
        Err(ErrorCode::ResourceLimit)
    );
    let version =
        br#"{"v":2,"kind":"response","request_id":"r","ok":true,"result":{"state":"running"}}"#;
    assert_eq!(
        fixture_response("version", Method::Status, version),
        Err(ErrorCode::UnsupportedVersion)
    );
}

#[test]
fn broken_pipe_before_response_is_invalid_frame() {
    let (server, client) = connected("broken");
    drop(server);
    let payload = ipc::encode_request("r", "status").unwrap();
    assert_eq!(
        exchange_client(
            client,
            Method::Status,
            "r",
            &payload,
            Instant::now() + FRAME_BUDGET
        ),
        Err(ErrorCode::InvalidFrame)
    );
}
