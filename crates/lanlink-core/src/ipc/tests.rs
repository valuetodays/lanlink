use super::*;

const REQUEST: &str =
    r#"{"v":1,"kind":"request","request_id":"r-1","method":"status","params":{}}"#;
const RESPONSE: &str =
    r#"{"v":1,"kind":"response","request_id":"r-1","ok":true,"result":{"state":"running"}}"#;

#[test]
fn request_roundtrip_and_json_escapes() {
    assert_eq!(encode_request("r-1", "status").unwrap(), REQUEST.as_bytes());
    let parsed = decode_request(REQUEST.as_bytes()).unwrap();
    assert_eq!(parsed.request_id, "r-1");
    assert_eq!(parsed.method, "status");
    let escaped = br#" {"params":{},"method":"st\u0061tus",
        "request_\u0069d":"r\u002d1","kind":"request","v":1} "#;
    assert_eq!(decode_request(escaped).unwrap(), parsed);
    assert!(encode_request("", "status").is_err());
    assert!(encode_request(&"a".repeat(65), "status").is_err());
    assert!(encode_request("r-1", "测试").is_err());
    assert!(encode_request(&"a".repeat(64), "other_method").is_ok());
}

#[test]
fn rejects_invalid_request_shapes_without_reflecting_input() {
    for bad in [
        REQUEST.replace(r#""v":1"#, r#""v":1,"\u0076":1"#),
        REQUEST.replace(r#""v":1"#, r#""v":1.0"#),
        REQUEST.replace(r#""v":1"#, r#""v":"1""#),
        REQUEST.replace(r#""v":1"#, r#""v":-1"#),
        REQUEST.replace(r#""method":"status","#, ""),
        REQUEST.replace(r#""params":{}"#, r#""params":{},"extra":0"#),
        REQUEST.replace(r#""params":{}"#, r#""params":[]"#),
        REQUEST.replace(r#""params":{}"#, r#""params":null"#),
        REQUEST.replace(r#""params":{}"#, r#""params":{"x":1,"x":2}"#),
        REQUEST.replace("r-1", "private invalid id"),
        REQUEST.replace("request\"", "event\""),
        format!("{REQUEST}x"),
        r#"[1,"request","r-1","status",{}]"#.to_owned(),
        "null".to_owned(),
    ] {
        let error = decode_request(bad.as_bytes()).unwrap_err();
        assert_eq!(error, ProtocolError::InvalidFrame);
        assert_eq!(error.to_string(), "INVALID_FRAME");
    }
    assert_eq!(decode_request(&[255]), Err(ProtocolError::InvalidFrame));
    assert_eq!(
        decode_request(REQUEST.replace(r#""v":1"#, r#""v":2"#).as_bytes()),
        Err(ProtocolError::UnsupportedVersion)
    );
    assert!(decode_request(&vec![b' '; MAX_FRAME + 1]).is_err());
}

#[test]
fn response_roundtrip_correlation_and_version() {
    let running = Outcome::Success(State::Running);
    assert_eq!(
        encode_response("r-1", running).unwrap(),
        RESPONSE.as_bytes()
    );
    assert_eq!(
        decode_response(RESPONSE.as_bytes(), "r-1").unwrap(),
        running
    );
    for outcome in [
        Outcome::Success(State::Stopping),
        Outcome::Failure(ErrorCode::UnknownMethod),
        Outcome::Failure(ErrorCode::AccessDenied),
        Outcome::Failure(ErrorCode::UnsupportedVersion),
    ] {
        let bytes = encode_response("id_1", outcome).unwrap();
        assert_eq!(decode_response(&bytes, "id_1").unwrap(), outcome);
    }
    assert_eq!(
        decode_response(RESPONSE.as_bytes(), "wrong"),
        Err(ProtocolError::InvalidFrame)
    );
    assert_eq!(
        decode_response(RESPONSE.replace(r#""v":1"#, r#""v":2"#).as_bytes(), "r-1"),
        Err(ProtocolError::UnsupportedVersion)
    );
}

#[test]
fn strict_response_exclusivity_and_nested_objects() {
    for bad in [
        RESPONSE.replace(r#""ok":true"#, r#""ok":false"#),
        RESPONSE.replace(r#""ok":true"#, r#""ok":true,"ok":true"#),
        RESPONSE.replace(r#""state":"running""#, r#""state":"running","state":"stopping""#),
        RESPONSE.replace(r#""state":"running""#, r#""state":"unknown""#),
        RESPONSE.replace(r#""state":"running""#, r#""state":"running","x":0"#),
        RESPONSE.replace(r#"{"state":"running"}"#, r#"["running"]"#),
        RESPONSE.replace(r#"{"state":"running"}"#, "null"),
        RESPONSE.replace(r#""result":"#, r#""error":null,"result":"#),
        RESPONSE.replace(r#","result":{"state":"running"}"#, ""),
        RESPONSE.replace("response\"", "event\""),
        format!("{RESPONSE}null"),
        r#"{"v":1,"kind":"response","request_id":"r-1","ok":false,"error":{"code":"UNKNOWN_METHOD","code":"INTERNAL"}}"#.to_owned(),
        r#"{"v":1,"kind":"response","request_id":"r-1","ok":false,"error":{"code":"UNRECOGNIZED"}}"#.to_owned(),
    ] {
        assert_eq!(
            decode_response(bad.as_bytes(), "r-1"),
            Err(ProtocolError::InvalidFrame)
        );
    }
}

#[test]
fn frame_roundtrip_at_maximum_with_fragmentation() {
    let payload = vec![b'a'; MAX_FRAME];
    let deadline = Instant::now() + FRAME_BUDGET;
    let mut wire = Vec::new();
    write_frame(
        &mut |buffer, write, observed| {
            assert!(write);
            assert_eq!(observed, deadline);
            let count = buffer.len().min(127);
            wire.extend_from_slice(&buffer[..count]);
            Ok(count)
        },
        &payload,
        deadline,
    )
    .unwrap();
    assert_eq!(&wire[..4], &[0, 1, 0, 0]);
    let mut remaining = wire.as_slice();
    let decoded = read_frame(
        &mut |buffer, write, observed| {
            assert!(!write);
            assert_eq!(observed, deadline);
            let count = buffer.len().min(remaining.len()).min(31);
            buffer[..count].copy_from_slice(&remaining[..count]);
            remaining = &remaining[count..];
            Ok(count)
        },
        deadline,
    )
    .unwrap();
    assert_eq!(decoded, payload);
    assert!(remaining.is_empty());
}

#[test]
fn frame_bounds_truncation_and_deadline() {
    for bytes in [
        &[0, 0, 0, 0][..],
        &[0, 1, 0, 1],
        &[0, 0],
        &[0, 0, 0, 2, b'{'],
    ] {
        let mut remaining = bytes;
        let error = read_frame(
            &mut |buffer, _, _| {
                let count = buffer.len().min(remaining.len());
                buffer[..count].copy_from_slice(&remaining[..count]);
                remaining = &remaining[count..];
                Ok(count)
            },
            Instant::now() + FRAME_BUDGET,
        )
        .unwrap_err();
        assert!(matches!(
            error.kind(),
            io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof
        ));
    }

    let expired = Instant::now();
    assert_eq!(
        read_frame(&mut |_, _, _| panic!("expired I/O"), expired)
            .unwrap_err()
            .kind(),
        io::ErrorKind::TimedOut
    );
    for bad in [Vec::new(), vec![0; MAX_FRAME + 1]] {
        assert_eq!(
            write_frame(
                &mut |_, _, _| panic!("invalid frame written"),
                &bad,
                Instant::now() + FRAME_BUDGET,
            )
            .unwrap_err()
            .kind(),
            io::ErrorKind::InvalidData
        );
    }
}

#[test]
fn daemon_routes_validated_methods_without_guessing_from_payload() {
    let escaped = br#"{"v":1,"kind":"request","request_id":"r",
        "method":"text_\u0073tatus","params":{}}"#;
    let DaemonRequest::Text(request) = decode_daemon_request(escaped).unwrap() else {
        panic!("expected typed text");
    };
    assert_eq!(request.request_id, "r");
    assert!(matches!(request.command, text::TextCommand::Status));
    for method in ["status", "stop", "users", "subscribe", "text_other"] {
        let payload = encode_request("r", method).unwrap();
        let DaemonRequest::Control(control) = decode_daemon_request(&payload).unwrap() else {
            panic!("expected ordinary request");
        };
        assert_eq!(control, decode_request(&payload).unwrap());
    }
}

#[test]
fn daemon_rejects_bad_text_params_instead_of_falling_back_to_control() {
    for method in ["text_send", "text_subscribe"] {
        let payload = encode_request("r", method).unwrap();
        assert!(decode_daemon_request(&payload).is_err());
    }
    for invalid in [
        r#""method":"text_status","params":{"session":"7"}"#,
        r#""method":"text_subscribe","params":{"session":7}"#,
        r#""method":"text_subscribe","params":{"session":"0"}"#,
        r#""method":"text_send","method":"stop","params":{}"#,
        r#""method":"stop","params":{"session":"7"}"#,
        r#""method":"text_status","params":[]"#,
    ] {
        let json = format!(r#"{{"v":1,"kind":"request","request_id":"r",{invalid}}}"#);
        assert!(decode_daemon_request(json.as_bytes()).is_err());
    }
}
