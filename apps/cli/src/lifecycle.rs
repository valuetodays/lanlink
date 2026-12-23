//! Lifecycle commands over the authenticated local IPC client.
use lanlink_core::ipc::{CONNECT_BUDGET, ErrorCode, FRAME_BUDGET, State};
use lanlink_ipc::Method;
use std::io::{self, Write};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Start,
    Status,
    Stop,
}

pub(crate) fn error_details(error: ErrorCode) -> (u8, &'static str) {
    match error {
        ErrorCode::NotRunning => (3, "NOT_RUNNING"),
        ErrorCode::AccessDenied => (4, "ACCESS_DENIED"),
        ErrorCode::Timeout => (5, "TIMEOUT"),
        ErrorCode::InvalidFrame => (6, "INVALID_FRAME"),
        ErrorCode::UnsupportedVersion => (7, "UNSUPPORTED_VERSION"),
        ErrorCode::AddressInUse => (8, "ADDRESS_IN_USE"),
        ErrorCode::UnknownMethod => (9, "UNKNOWN_METHOD"),
        ErrorCode::ResourceLimit => (10, "RESOURCE_LIMIT"),
        ErrorCode::SubscriptionOverflow => (11, "SUBSCRIPTION_OVERFLOW"),
        ErrorCode::Internal => (1, "INTERNAL"),
    }
}

fn call(method: Method, deadline: Instant) -> Result<State, ErrorCode> {
    let id = format!("cli-{}-{}", std::process::id(), method.as_str());
    lanlink_ipc::request_until(method, &id, deadline)
}

fn execute(
    action: Action,
    mut request: impl FnMut(Method, Instant) -> Result<State, ErrorCode>,
    convergence_budget: Duration,
) -> Result<&'static str, ErrorCode> {
    let deadline = Instant::now() + CONNECT_BUDGET + FRAME_BUDGET;
    match action {
        Action::Start => crate::start::execute(request, convergence_budget),
        Action::Status => match request(Method::Status, deadline)? {
            State::Running => Ok("running"),
            State::Stopping => Err(ErrorCode::InvalidFrame),
        },
        Action::Stop => {
            // Issue stop only once. A lost acknowledgement is not success.
            if request(Method::Stop, deadline)? != State::Stopping {
                return Err(ErrorCode::InvalidFrame);
            }
            // An acknowledgement is not yet endpoint release. Follow with
            // bounded read-only status probes, never a second stop or a kill.
            let deadline = Instant::now() + convergence_budget;
            loop {
                let now = Instant::now();
                if now >= deadline {
                    return Err(ErrorCode::Timeout);
                }
                let probe_deadline = (now + Duration::from_millis(500)).min(deadline);
                let outcome = request(Method::Status, probe_deadline);
                if Instant::now() >= deadline {
                    return Err(ErrorCode::Timeout);
                }
                match outcome {
                    Err(ErrorCode::NotRunning) => return Ok("stopped"),
                    Ok(State::Running) | Err(ErrorCode::Timeout | ErrorCode::InvalidFrame) => {}
                    Ok(State::Stopping) => return Err(ErrorCode::InvalidFrame),
                    Err(error) => return Err(error),
                }
                thread::sleep(
                    deadline
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_millis(50)),
                );
            }
        }
    }
}

fn report(
    result: Result<&'static str, ErrorCode>,
    json: bool,
    out: &mut impl Write,
    err: &mut impl Write,
) -> io::Result<u8> {
    match result {
        Ok(state) => {
            if json {
                writeln!(out, "{{\"ok\":true,\"state\":\"{state}\"}}")?;
            } else {
                writeln!(out, "{state}")?;
            }
            out.flush()?;
            Ok(0)
        }
        Err(error) => {
            let (code, name) = error_details(error);
            // Only fixed identifiers are interpolated, never untrusted input.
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

pub fn run(
    action: Action,
    json: bool,
    out: &mut impl Write,
    err: &mut impl Write,
) -> io::Result<u8> {
    report(
        execute(action, call, Duration::from_secs(10)),
        json,
        out,
        err,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_and_stop_converge_without_repeating_stop() {
        let mut seen = Vec::new();
        let mut responses = [
            Ok(State::Stopping),
            Err(ErrorCode::InvalidFrame),
            Ok(State::Running),
            Err(ErrorCode::NotRunning),
        ]
        .into_iter();
        assert_eq!(
            execute(
                Action::Stop,
                |method, _| {
                    seen.push(method);
                    responses.next().unwrap()
                },
                Duration::from_secs(10)
            ),
            Ok("stopped")
        );
        assert_eq!(
            seen,
            [Method::Stop, Method::Status, Method::Status, Method::Status]
        );
        assert_eq!(
            execute(
                Action::Status,
                |method, _| {
                    assert_eq!(method, Method::Status);
                    Ok(State::Running)
                },
                Duration::from_secs(10)
            ),
            Ok("running")
        );
    }

    #[test]
    fn failed_stop_does_not_retry_or_claim_success() {
        let mut calls = 0;
        assert_eq!(
            execute(
                Action::Stop,
                |_, _| {
                    calls += 1;
                    Err(ErrorCode::Timeout)
                },
                Duration::from_secs(10)
            ),
            Err(ErrorCode::Timeout)
        );
        assert_eq!(calls, 1);
        assert_eq!(
            execute(
                Action::Stop,
                |method, _| match method {
                    Method::Stop => Ok(State::Stopping),
                    Method::Status => Err(ErrorCode::AccessDenied),
                },
                Duration::from_secs(10)
            ),
            Err(ErrorCode::AccessDenied)
        );
    }

    #[test]
    fn convergence_deadline_is_not_reset() {
        let start = Instant::now();
        let budget = Duration::from_millis(25);
        assert_eq!(
            execute(
                Action::Stop,
                |method, _| match method {
                    Method::Stop => Ok(State::Stopping),
                    Method::Status => Ok(State::Running),
                },
                budget
            ),
            Err(ErrorCode::Timeout)
        );
        assert!(start.elapsed() >= budget);
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn output_and_error_codes_are_stable() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(report(Ok("running"), true, &mut out, &mut err).unwrap(), 0);
        assert_eq!(out, b"{\"ok\":true,\"state\":\"running\"}\n");
        assert!(err.is_empty());
        out.clear();
        for (error, code, name) in [
            (ErrorCode::Internal, 1, "INTERNAL"),
            (ErrorCode::NotRunning, 3, "NOT_RUNNING"),
            (ErrorCode::AccessDenied, 4, "ACCESS_DENIED"),
            (ErrorCode::Timeout, 5, "TIMEOUT"),
            (ErrorCode::InvalidFrame, 6, "INVALID_FRAME"),
            (ErrorCode::UnsupportedVersion, 7, "UNSUPPORTED_VERSION"),
            (ErrorCode::AddressInUse, 8, "ADDRESS_IN_USE"),
            (ErrorCode::UnknownMethod, 9, "UNKNOWN_METHOD"),
            (ErrorCode::ResourceLimit, 10, "RESOURCE_LIMIT"),
            (ErrorCode::SubscriptionOverflow, 11, "SUBSCRIPTION_OVERFLOW"),
        ] {
            assert_eq!(report(Err(error), true, &mut out, &mut err).unwrap(), code);
            assert!(out.is_empty());
            assert_eq!(
                err,
                format!("{{\"ok\":false,\"error\":\"{name}\"}}\n").as_bytes()
            );
            err.clear();
        }
    }
}
