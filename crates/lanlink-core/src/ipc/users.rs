//! Read-only v1 discovery query. A disabled daemon cannot report observations.
use super::{
    ErrorBody, ErrorCode, ProtocolError, ResponseIn, VERSION, encode, identifier, object, version,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UsersOutcome {
    Disabled,
    Failure(ErrorCode),
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum DiscoveryState {
    Disabled,
}

// P02.05A deliberately accepts only the disabled state. The live snapshot
// schema must be defined and bounded before any network session is enabled.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DisabledBody {
    discovery: DiscoveryState,
    total: u32,
    peers: [(); 0],
}

#[derive(Serialize)]
struct UsersResponse<'a> {
    v: u64,
    kind: &'static str,
    request_id: &'a str,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<DisabledBody>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<ErrorBody>,
}

pub fn encode_response(
    request_id: &str,
    outcome: UsersOutcome,
) -> Result<Vec<u8>, ProtocolError> {
    if !identifier(request_id) {
        return Err(ProtocolError::InvalidFrame);
    }
    let (result, error) = match outcome {
        UsersOutcome::Disabled => (
            Some(DisabledBody {
                discovery: DiscoveryState::Disabled,
                total: 0,
                peers: [],
            }),
            None,
        ),
        UsersOutcome::Failure(code) => (None, Some(ErrorBody { code })),
    };
    encode(&UsersResponse {
        v: VERSION,
        kind: "response",
        request_id,
        ok: result.is_some(),
        result,
        error,
    })
}

pub fn decode_response(
    payload: &[u8],
    expected_request_id: &str,
) -> Result<UsersOutcome, ProtocolError> {
    let response: ResponseIn = object(payload)?;
    version(response.v)?;
    if response.kind != "response"
        || !identifier(&response.request_id)
        || response.request_id != expected_request_id
    {
        return Err(ProtocolError::InvalidFrame);
    }
    match (response.ok, response.result, response.error) {
        (true, Some(result), None) => {
            let body: DisabledBody = object(result.get().as_bytes())?;
            if body.total != 0 || !body.peers.is_empty() {
                return Err(ProtocolError::InvalidFrame);
            }
            Ok(UsersOutcome::Disabled)
        }
        (false, None, Some(error)) => {
            let body: ErrorBody = object(error.get().as_bytes())?;
            Ok(UsersOutcome::Failure(body.code))
        }
        _ => Err(ProtocolError::InvalidFrame),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISABLED: &str = r#"{"v":1,"kind":"response","request_id":"r","ok":true,"result":{"discovery":"disabled","total":0,"peers":[]}}"#;

    #[test]
    fn disabled_and_failure_round_trip() {
        assert_eq!(
            encode_response("r", UsersOutcome::Disabled).unwrap(),
            DISABLED.as_bytes()
        );
        assert_eq!(
            decode_response(DISABLED.as_bytes(), "r"),
            Ok(UsersOutcome::Disabled)
        );
        let failed = encode_response("r", UsersOutcome::Failure(ErrorCode::ResourceLimit)).unwrap();
        assert_eq!(
            decode_response(&failed, "r"),
            Ok(UsersOutcome::Failure(ErrorCode::ResourceLimit))
        );
        assert!(encode_response("bad id", UsersOutcome::Disabled).is_err());
        assert!(decode_response(DISABLED.as_bytes(), "other").is_err());
    }

    #[test]
    fn rejects_false_and_ambiguous_snapshots() {
        for payload in [
            DISABLED.replace("disabled", "enabled"),
            DISABLED.replace("\"total\":0", "\"total\":1"),
            DISABLED.replace("\"peers\":[]", "\"peers\":[null]"),
            DISABLED.replace("\"peers\":[]", "\"peers\":[{}]"),
            DISABLED.replace("\"peers\":[]", "\"peers\":null"),
            DISABLED.replace(",\"peers\":[]", ""),
            DISABLED.replace("\"total\":0", "\"total\":0,\"total\":0"),
            DISABLED.replace("\"total\":0", "\"total\":0,\"extra\":0"),
            DISABLED.replace(
                r#"{"discovery":"disabled","total":0,"peers":[]}"#,
                r#"["disabled",0,[]]"#,
            ),
            DISABLED.replace("\"ok\":true", "\"ok\":false"),
            DISABLED.replace("\"ok\":true", "\"ok\":true,\"error\":null"),
            DISABLED.replace("\"kind\":\"response\"", "\"kind\":\"event\""),
        ] {
            assert_eq!(
                decode_response(payload.as_bytes(), "r"),
                Err(ProtocolError::InvalidFrame),
                "{payload}"
            );
        }
        assert_eq!(
            decode_response(DISABLED.replace("\"v\":1", "\"v\":2").as_bytes(), "r"),
            Err(ProtocolError::UnsupportedVersion)
        );
    }
}
