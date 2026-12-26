//! Linux test harness only. Both roles enter after the namespace guards.
use super::{Instance, recover_candidate_at};
use crate::STOP;
use crate::text_delivery::TextService;
use lanlink_core::ipc::text::events::TextEventData;
use lanlink_core::ipc::text::{TextAvailability, TextSendRequest};
use lanlink_core::ipc::{self, ErrorCode, Outcome, State};
use lanlink_core::ipmsg_text::TextEncoding;
use lanlink_core::peer_table::PeerKey;
use lanlink_core::text_send::SendStatus;
use lanlink_ipc::subscription::ReceiveError;
use lanlink_ipc::test_fixture::{
    Connection, text_candidate, text_send, text_status, text_subscribe,
};
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::Path;
use std::time::{Duration, Instant};

pub(super) const NAMESPACE: &str = "test-b2c2";

pub(super) fn serve(
    instance: Instance,
    directory: &Path,
    args: &[OsString],
    revoke: bool,
) -> io::Result<()> {
    let bound = recover_candidate_at(instance, directory, |numbers| {
        crate::text_candidate::bind_private_ipc(args, numbers)
    })?;
    let mut service = TextService::from_pending(bound.instance, bound.source)?;
    let mut revocations = 0;
    let deadline = Instant::now() + Duration::from_secs(20);
    crate::run_until(&STOP, || {
        assert!(Instant::now() < deadline, "private IPC server timeout");
        if service.poll()? {
            revocations += 1;
        }
        Ok(())
    })?;
    assert_eq!(revocations, usize::from(revoke));
    service.stop()
}

fn await_state(expected: TextAvailability) {
    let end = Instant::now() + Duration::from_secs(4);
    loop {
        let actual = text_status(NAMESPACE, "status").unwrap();
        if actual == expected {
            return;
        }
        assert!(Instant::now() < end, "unexpected IPC state {actual:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn send_request(scope: u32, session: u64) -> TextSendRequest {
    TextSendRequest {
        session,
        peer: PeerKey {
            interface_scope: scope,
            endpoint: "192.0.2.2:2425".parse().unwrap(),
            sender_name: b"allowed".to_vec(),
            sender_host: b"host".to_vec(),
        },
        encoding: TextEncoding::Ascii,
        body: "ipc-fixture".into(),
        request_ack: true,
    }
}

pub(super) fn client(scope: u32, revoke: bool) {
    use TextAvailability::{Active, Closed, Pending};

    assert_eq!(text_status(NAMESPACE, "pending"), Ok(Pending));
    let epoch = text_candidate(NAMESPACE, "candidate").unwrap();
    assert_eq!(epoch, 1);
    let request = || send_request(scope, epoch);
    assert_eq!(
        text_send(NAMESPACE, "early", request()),
        Err(ErrorCode::AccessDenied)
    );
    assert!(matches!(
        text_subscribe(NAMESPACE, "stale", epoch + 1, &STOP),
        Err(ReceiveError::Protocol(ErrorCode::AccessDenied))
    ));
    let mut stream = text_subscribe(NAMESPACE, "live", epoch, &STOP).unwrap();
    await_state(Active(epoch));
    let mut wrong = request();
    wrong.peer.sender_host = b"other".to_vec();
    assert_eq!(
        text_send(NAMESPACE, "wrong", wrong),
        Err(ErrorCode::AccessDenied)
    );
    assert_eq!(
        text_send(NAMESPACE, "mismatch", send_request(scope, epoch + 1)),
        Err(ErrorCode::AccessDenied)
    );
    println!("B2C2_ACTIVE");
    io::stdout().flush().unwrap();

    let end = Instant::now() + Duration::from_secs(5);
    let event = stream.receive_next(Some(end), &STOP);
    if revoke {
        assert!(matches!(event, Err(ReceiveError::Disconnected)));
        await_state(Closed);
        assert_eq!(
            text_send(NAMESPACE, "late", request()),
            Err(ErrorCode::AccessDenied)
        );
        assert!(matches!(
            text_subscribe(NAMESPACE, "replay", epoch, &STOP),
            Err(ReceiveError::Protocol(ErrorCode::AccessDenied))
        ));
    } else {
        let TextEventData::Received(item) = event.unwrap().data else {
            panic!("missing native received event");
        };
        assert_eq!(item.session, epoch);
        assert!(item.peer == request().peer);
        assert_eq!(item.packet_number, 201);
        assert_eq!(item.encoding, TextEncoding::Ascii);
        assert!(item.request_ack && item.body == "peer-fixture");

        let id = text_send(NAMESPACE, "submit", request()).unwrap();
        assert_eq!(id.session, epoch);
        let end = Instant::now() + Duration::from_secs(5);
        let event = stream.receive_next(Some(end), &STOP).unwrap();
        let TextEventData::SendStatus(terminal) = event.data else {
            panic!("missing native terminal event");
        };
        assert_eq!(terminal.id, id);
        assert_eq!(terminal.status, SendStatus::AckMatched);
    }

    // Hold the live stream through STOP so the normal path must emit EXIT.
    stop_server();
    drop(stream);
    println!("[PASS] B2c2 typed IPC client verified");
}

fn stop_server() {
    let mut control = Connection::connect(NAMESPACE).unwrap();
    control.send("finish", "stop").unwrap();
    let reply = control.receive().unwrap();
    assert_eq!(
        ipc::decode_response(&reply, "finish").unwrap(),
        Outcome::Success(State::Stopping)
    );
}

// Fresh client after the only subscriber was killed. The server must release
// UDP before STOP, continue serving local control and never reauthorize.
pub(super) fn after_client_loss(scope: u32, finish: bool) {
    await_state(TextAvailability::Closed);
    drop(std::net::UdpSocket::bind("0.0.0.0:2425").unwrap());
    assert_eq!(
        text_candidate(NAMESPACE, "again"),
        Err(ErrorCode::AccessDenied)
    );
    assert_eq!(
        text_send(NAMESPACE, "old", send_request(scope, 1)),
        Err(ErrorCode::AccessDenied)
    );
    assert!(matches!(
        text_subscribe(NAMESPACE, "replay", 1, &STOP),
        Err(ReceiveError::Protocol(ErrorCode::AccessDenied))
    ));
    if finish {
        stop_server();
    }
    println!("[PASS] B2c3 closed, UDP released and old epoch denied, finish={finish}");
}
