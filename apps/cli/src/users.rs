//! Explicitly distinguish disabled discovery from an empty observed network.
use std::io::{self, Write};

fn report(
    result: Result<(), lanlink_core::ipc::ErrorCode>,
    json: bool,
    out: &mut impl Write,
    err: &mut impl Write,
) -> io::Result<u8> {
    match result {
        Ok(()) => {
            if json {
                writeln!(
                    out,
                    "{{\"ok\":true,\"discovery\":\"disabled\",\"total\":0,\"peers\":[]}}"
                )?;
            } else {
                writeln!(out, "Discovery disabled; no devices observed.")?;
            }
            out.flush()?;
            Ok(0)
        }
        Err(error) => {
            let (code, name) = crate::lifecycle::error_details(error);
            if json {
                writeln!(err, "{{\"ok\":false,\"error\":\"{name}\"}}")?;
            } else {
                writeln!(err, "Error: {name}")?;
            }
            err.flush()?;
            Ok(code)
        }
    }
}

pub fn run(json: bool, out: &mut impl Write, err: &mut impl Write) -> io::Result<u8> {
    let request_id = format!("cli-{}-users", std::process::id());
    report(lanlink_ipc::users::query(&request_id), json, out, err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lanlink_core::ipc::ErrorCode;

    #[test]
    fn disabled_and_not_running_are_distinct() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(report(Ok(()), true, &mut out, &mut err).unwrap(), 0);
        assert_eq!(
            out,
            b"{\"ok\":true,\"discovery\":\"disabled\",\"total\":0,\"peers\":[]}\n"
        );
        assert!(err.is_empty());
        out.clear();
        assert_eq!(
            report(Err(ErrorCode::NotRunning), true, &mut out, &mut err).unwrap(),
            3
        );
        assert!(out.is_empty());
        assert_eq!(err, b"{\"ok\":false,\"error\":\"NOT_RUNNING\"}\n");
    }
}
