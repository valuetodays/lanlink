//! Initial LanLink command-line entry point.
#![forbid(unsafe_code)]

use lanlink_core::logging::{Event, Level, LogConfig, Logger, Role};
use std::env;
use std::ffi::OsString;
use std::io::{self, Write};
use std::process::ExitCode;
use std::time::Instant;

mod lifecycle;
#[cfg(lanlink_ci_timing)]
mod send_timing;
mod sendtext;
mod start;
mod subscription;
mod text;
mod users;

const HELP: &str = "\
Usage: lanlink [COMMAND]

Commands:
  help, /help, --help, -h        Show this help
  version, /version, --version, -V  Show the version
  buildinfo, /buildinfo, --build-info  Show build provenance
  start, /start [--json]        Start the local daemon
  status, /status [--json]      Query the local daemon
  stop, /stop [--json]          Stop the local daemon
  users, /users [--json]        Query discovery status and devices
  listen, /listen [--jsonl]     Listen for new local events
  receive, /receive [--timeout SECONDS] [--json]  Receive one new event
  /receive /timeout:SECONDS     Windows-style timeout

  sendtext, /sendtext --to KEY --subscribe --stdin [--json]
      Active session only. KEY = SCOPE/IP:PORT/NAME_HEX/HOST_HEX from users --json.
      Read UTF-8 to EOF. ACK matching does not prove identity, delivery or reading.
  textstatus, /textstatus [--json]  Check text availability without subscribing
  listentext, /listentext [--jsonl]  Subscribe to all authorized plaintext messages
  receivetext, /receivetext [--timeout SECONDS] [--json]  Subscribe for one message

Discovery and text are off by default. File transfer is not implemented yet.
Text subscriptions may activate a prepared session. No history or automatic reconnect.
";

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Help,
    Version,
    BuildInfo,
    Lifecycle(lifecycle::Action, bool),
    Subscription(subscription::Options),
    Users(bool),
    TextStatus(bool),
    SendText(sendtext::Options),
    TextStream(subscription::Options),
}

fn parse(args: &[OsString]) -> Option<Command> {
    if let Some(options) = sendtext::parse(args) {
        return Some(Command::SendText(options));
    }
    if let Some(options) = subscription::parse(args) {
        return Some(Command::Subscription(options));
    }
    if let Some((name, rest)) = args.split_first() {
        let receive = match name.to_str()? {
            "listentext" | "/listentext" => Some(false),
            "receivetext" | "/receivetext" => Some(true),
            _ => None,
        };
        if let Some(once) = receive {
            return subscription::parse_options(rest, once).map(Command::TextStream);
        }
    }
    match args {
        [] => Some(Command::Help),
        [arg] => match arg.to_str() {
            Some("help" | "/help" | "--help" | "-h") => Some(Command::Help),
            Some("version" | "/version" | "--version" | "-V") => Some(Command::Version),
            Some("buildinfo" | "/buildinfo" | "--build-info") => Some(Command::BuildInfo),
            Some("start" | "/start") => Some(Command::Lifecycle(lifecycle::Action::Start, false)),
            Some("status" | "/status") => {
                Some(Command::Lifecycle(lifecycle::Action::Status, false))
            }
            Some("stop" | "/stop") => Some(Command::Lifecycle(lifecycle::Action::Stop, false)),
            Some("users" | "/users") => Some(Command::Users(false)),
            Some("textstatus" | "/textstatus") => Some(Command::TextStatus(false)),
            _ => None,
        },
        [arg, format] if format == "--json" => match arg.to_str() {
            Some("start" | "/start") => Some(Command::Lifecycle(lifecycle::Action::Start, true)),
            Some("status" | "/status") => Some(Command::Lifecycle(lifecycle::Action::Status, true)),
            Some("stop" | "/stop") => Some(Command::Lifecycle(lifecycle::Action::Stop, true)),
            Some("users" | "/users") => Some(Command::Users(true)),
            Some("textstatus" | "/textstatus") => Some(Command::TextStatus(true)),
            _ => None,
        },
        _ => None,
    }
}

fn run(args: &[OsString], out: &mut impl Write, err: &mut impl Write) -> io::Result<u8> {
    match parse(args) {
        Some(Command::Help) => {
            out.write_all(HELP.as_bytes())?;
            out.flush()?;
            Ok(0)
        }
        Some(Command::Version) => {
            writeln!(out, "{}", lanlink_core::version_line())?;
            out.flush()?;
            Ok(0)
        }
        Some(Command::BuildInfo) => {
            writeln!(out, "{}", lanlink_core::build_info())?;
            out.flush()?;
            Ok(0)
        }
        Some(Command::Lifecycle(action, json)) => lifecycle::run(action, json, out, err),
        Some(Command::Subscription(options)) => subscription::run(options, out, err),
        Some(Command::Users(json)) => users::run(json, out, err),
        Some(Command::SendText(options)) => sendtext::run(options, out, err),
        Some(Command::TextStatus(json)) => text::status(json, out, err),
        Some(Command::TextStream(options)) => text::stream(options, out, err),
        None => {
            // Do not echo user input: arguments may contain private messages or paths.
            writeln!(
                err,
                "Error: unsupported command or arguments. See lanlink /help."
            )?;
            err.flush()?;
            Ok(2)
        }
    }
}

fn cli_event(level: Level, name: &'static str, code: Option<u8>, start: Instant) -> Event {
    Event {
        level,
        component: "cli",
        name,
        request_id: None,
        result: code,
        elapsed: Some(start.elapsed()),
    }
}

fn main() -> ExitCode {
    let start = Instant::now();
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    let mut out = io::stdout().lock();
    let mut err = io::stderr().lock();
    let logger = match LogConfig::from_env().and_then(|config| Logger::new(config, Role::Cli)) {
        Ok(logger) => logger,
        Err(_) => {
            let _ = writeln!(err, "Error: unable to initialize file logging.");
            return ExitCode::FAILURE;
        }
    };
    if logger
        .record(cli_event(Level::Info, "started", None, start))
        .is_err()
    {
        let _ = writeln!(err, "Error: unable to write diagnostic log.");
        return ExitCode::FAILURE;
    }
    let (code, level, event) = match run(&args, &mut out, &mut err) {
        Ok(0) => (0, Level::Info, "command_completed"),
        Ok(code) => (code, Level::Warn, "command_rejected"),
        Err(_) => {
            let _ = writeln!(err, "Error: unable to write command output.");
            (1, Level::Error, "output_failed")
        }
    };
    if logger
        .record(cli_event(level, event, Some(code), start))
        .is_err()
    {
        let _ = writeln!(err, "Error: unable to write diagnostic log.");
        return ExitCode::FAILURE;
    }
    #[cfg(lanlink_ci_timing)]
    if code == 0 && send_timing::report(start, &mut err).is_err() {
        return ExitCode::FAILURE;
    }
    ExitCode::from(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_recognizes_only_supported_commands() {
        assert_eq!(parse(&[]), Some(Command::Help));
        for alias in ["help", "/help", "--help", "-h"] {
            assert_eq!(parse(&[alias.into()]), Some(Command::Help));
        }
        for alias in ["version", "/version", "--version", "-V"] {
            assert_eq!(parse(&[alias.into()]), Some(Command::Version));
        }
        for alias in ["buildinfo", "/buildinfo", "--build-info"] {
            assert_eq!(parse(&[alias.into()]), Some(Command::BuildInfo));
        }
        for (alias, action) in [
            ("start", lifecycle::Action::Start),
            ("/start", lifecycle::Action::Start),
            ("status", lifecycle::Action::Status),
            ("/status", lifecycle::Action::Status),
            ("stop", lifecycle::Action::Stop),
            ("/stop", lifecycle::Action::Stop),
        ] {
            assert_eq!(
                parse(&[alias.into()]),
                Some(Command::Lifecycle(action, false))
            );
            assert_eq!(
                parse(&[alias.into(), "--json".into()]),
                Some(Command::Lifecycle(action, true))
            );
            assert_eq!(parse(&[alias.into(), "extra".into()]), None);
        }
        for alias in ["users", "/users"] {
            assert_eq!(parse(&[alias.into()]), Some(Command::Users(false)));
            assert_eq!(
                parse(&[alias.into(), "--json".into()]),
                Some(Command::Users(true))
            );
            assert_eq!(parse(&[alias.into(), "extra".into()]), None);
        }
        for invalid in ["", "HELP", "--unknown", "/sendtext", "/START"] {
            assert_eq!(parse(&[invalid.into()]), None);
        }
        assert_eq!(parse(&["/help".into(), "extra".into()]), None);
    }

    #[test]
    fn output_write_failure_is_propagated() {
        struct Broken;
        impl Write for Broken {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let error =
            run(&["/version".into()], &mut Broken, &mut Vec::new()).expect_err("write must fail");
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    }
}
