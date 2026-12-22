//! Initial LanLink command-line entry point.
#![forbid(unsafe_code)]

use std::env;
use std::ffi::OsString;
use std::io::{self, Write};
use std::process::ExitCode;

const HELP: &str = "\
Usage: lanlink [COMMAND]

Commands:
  help, /help, --help, -h        Show this help
  version, /version, --version, -V  Show the version

Network communication is not implemented yet.
";

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Help,
    Version,
}

fn parse(args: &[OsString]) -> Option<Command> {
    match args {
        [] => Some(Command::Help),
        [arg] => match arg.to_str() {
            Some("help" | "/help" | "--help" | "-h") => Some(Command::Help),
            Some("version" | "/version" | "--version" | "-V") => Some(Command::Version),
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

fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    let mut out = io::stdout().lock();
    let mut err = io::stderr().lock();
    match run(&args, &mut out, &mut err) {
        Ok(code) => ExitCode::from(code),
        Err(_) => {
            let _ = writeln!(err, "Error: unable to write command output.");
            ExitCode::FAILURE
        }
    }
}
