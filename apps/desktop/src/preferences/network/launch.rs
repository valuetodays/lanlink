//! One explicitly requested foreground child. Never issue a global IPC stop.
use super::{AdapterAddress, InterfaceSelection, is_candidate, snapshot};
use lanlink_core::ipc::{ErrorCode, State};
use lanlink_ipc::Method;
use lanlink_network::desktop_review::{MODE, encode, valid_alias, write_frame};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const EXISTING: &str = "A Daemon already owns this session. No replacement attempted.";
const FAILED: &str = "Discovery startup failed. Check the matching Daemon and local permissions.";
const CHANGED: &str = "Network changed or unavailable. List and review interfaces again.";
const READY: &str = "This Desktop started the discovery Daemon. Local bind succeeded.";
const REVOKED: &str = "Discovery revoked. The local Daemon remains available.";
const STOPPING: &str = "Stop requested for this Daemon. Waiting for exit.";
const UNCERTAIN: &str = "Cannot confirm exit. Check Daemon status before taking action.";

type Result<T> = std::result::Result<T, &'static str>;

pub(super) struct Request {
    pub(super) choice: InterfaceSelection,
    pub(super) rows: Vec<AdapterAddress>,
    pub(super) name: String,
    pub(super) host: String,
}

impl Request {
    fn check(
        &self,
        status: std::result::Result<State, ErrorCode>,
        scan: impl FnOnce() -> io::Result<Vec<AdapterAddress>>,
    ) -> Result<Vec<u8>> {
        match status {
            Err(ErrorCode::NotRunning) => {}
            Ok(_) => return Err(EXISTING),
            Err(_) => return Err("Cannot verify Daemon absence. No launch attempted."),
        }
        if !valid_alias(&self.name) || !valid_alias(&self.host) {
            return Err("Invalid discovery aliases.");
        }
        let rows = scan().map_err(|_| CHANGED)?;
        if rows != self.rows || !is_candidate(&rows, self.choice) {
            return Err(CHANGED);
        }
        encode(&rows).map_err(|_| CHANGED)
    }

    fn command(&self, path: &Path) -> Command {
        let choice = self.choice;
        let mut command = Command::new(path);
        command
            .arg("--foreground")
            .arg(MODE)
            .arg(choice.index.to_string())
            .arg(format!("{}/{}", choice.address, choice.prefix))
            .arg(&self.name)
            .arg(&self.host)
            .arg("--ack-plaintext")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        command
    }

    fn launch(self, events: Sender<Event>, stop: Receiver<()>) -> Result<()> {
        let id = format!("desktop-{}-discovery", std::process::id());
        let review = self.check(lanlink_ipc::request(Method::Status, &id), snapshot)?;
        let exe = std::env::current_exe().map_err(|_| FAILED)?;
        let name = if cfg!(windows) {
            "lanlink-daemon.exe"
        } else {
            "lanlink-daemon"
        };
        let path = exe.with_file_name(name);
        if !path.is_absolute() || !path.is_file() {
            return Err("Matching lanlink-daemon missing next to Desktop.");
        }
        let child = self.command(&path).spawn().map_err(|_| FAILED)?;
        supervise(child, review, events, stop)
    }
}

enum Event {
    Ready,
    Revoked,
    Uncertain,
}

fn reply(reader: &mut impl BufRead) -> Result<()> {
    let mut line = Vec::new();
    reader
        .take(24)
        .read_until(b'\n', &mut line)
        .map_err(|_| FAILED)?;
    match line.as_slice() {
        b"READY\n" => Ok(()),
        b"OCCUPIED\n" => Err(EXISTING),
        b"PORT\n" => Err("Discovery UDP port unavailable."),
        b"REJECTED\n" => Err("Daemon rejected discovery. Review network and permissions."),
        _ => Err(FAILED),
    }
}

fn handshake(child: &mut Child, review: Vec<u8>, events: Sender<Event>) -> Result<ChildStdin> {
    let mut input = child.stdin.take().ok_or(FAILED)?;
    let mut output = BufReader::new(child.stdout.take().ok_or(FAILED)?);
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("desktop-discovery-pipe".to_owned())
        .spawn(move || {
            if write_frame(&mut input, &review).is_err() {
                return;
            }
            drop(review);
            let result = reply(&mut output);
            let ready = result.is_ok();
            if tx.send(result.map(|_| input)).is_err() || !ready {
                return;
            }
            let mut revoked = [0; 8];
            if output.read_exact(&mut revoked).is_ok() && &revoked == b"REVOKED\n" {
                let _ = events.send(Event::Revoked);
            }
        })
        .map_err(|_| FAILED)?;
    rx.recv_timeout(Duration::from_secs(10))
        .map_err(|e| match e {
            mpsc::RecvTimeoutError::Timeout => "Timed out waiting for discovery startup.",
            mpsc::RecvTimeoutError::Disconnected => FAILED,
        })?
}

fn supervise(
    mut child: Child,
    review: Vec<u8>,
    events: Sender<Event>,
    stop: Receiver<()>,
) -> Result<()> {
    let mut input = match handshake(&mut child, review, events.clone()) {
        Ok(input) => input,
        Err(reason) => {
            if child.try_wait().ok().flatten().is_none() {
                let _ = child.kill();
            }
            child.wait().map_err(|_| UNCERTAIN)?;
            return Err(reason);
        }
    };
    let _ = events.send(Event::Ready);
    let mut deadline = None;
    loop {
        if let Some(status) = child.try_wait().map_err(|_| UNCERTAIN)? {
            if status.success() {
                return Ok(());
            }
            return Err("The discovery Daemon exited with an error.");
        }
        if stop.try_recv().is_ok() {
            if input.write_all(b"S").is_err() {
                let _ = events.send(Event::Uncertain);
            } else {
                deadline = Some(Instant::now() + Duration::from_secs(5));
            }
        }
        if deadline.is_some_and(|end| Instant::now() >= end) {
            deadline = None;
            let _ = events.send(Event::Uncertain);
        }
        thread::sleep(Duration::from_millis(100));
    }
}

struct Job {
    handle: JoinHandle<Result<()>>,
    events: Receiver<Event>,
    stop: Sender<()>,
}

#[derive(Default)]
pub(super) struct Manager {
    job: Option<Job>,
    pub(super) notice: &'static str,
    pub(super) can_stop: bool,
}

impl Manager {
    pub(super) fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub(super) fn start(&mut self, request: Request) {
        if self.busy() {
            return;
        }
        let (tx, events) = mpsc::channel();
        let (stop, rx) = mpsc::channel();
        let task = thread::Builder::new()
            .name("desktop-discovery".to_owned())
            .spawn(move || request.launch(tx, rx));
        match task {
            Ok(handle) => {
                self.job = Some(Job {
                    handle,
                    events,
                    stop,
                });
                self.notice = "Checking Daemon and network before discovery...";
            }
            Err(_) => self.notice = FAILED,
        }
    }

    pub(super) fn stop(&mut self) {
        if self.can_stop
            && let Some(job) = &self.job
        {
            self.can_stop = false;
            self.notice = STOPPING;
            let _ = job.stop.send(());
        }
    }

    pub(super) fn poll(&mut self) {
        let Some(job) = &self.job else {
            return;
        };
        for event in job.events.try_iter() {
            match event {
                Event::Ready => {
                    self.can_stop = true;
                    if self.notice != REVOKED {
                        self.notice = READY;
                    }
                }
                Event::Revoked if self.notice != STOPPING => self.notice = REVOKED,
                Event::Revoked => {}
                Event::Uncertain => self.notice = UNCERTAIN,
            }
        }
        if job.handle.is_finished()
            && let Some(job) = self.job.take()
        {
            self.can_stop = false;
            self.notice = match job.handle.join() {
                Ok(Ok(())) => "The discovery Daemon started here has exited.",
                Ok(Err(reason)) => reason,
                Err(_) => UNCERTAIN,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::network::tests::sample;

    fn request() -> Request {
        Request {
            choice: sample()[0].interface.selection,
            rows: sample(),
            name: "alias".into(),
            host: "host".into(),
        }
    }

    #[test]
    fn only_confirmed_absence_and_exact_snapshot_can_proceed() {
        for status in [
            Ok(State::Running),
            Ok(State::Stopping),
            Err(ErrorCode::AccessDenied),
            Err(ErrorCode::Timeout),
            Err(ErrorCode::InvalidFrame),
        ] {
            let result = request().check(status, || panic!("must not enumerate"));
            assert!(result.is_err());
        }
        let absent = Err(ErrorCode::NotRunning);
        let mut changed = sample();
        changed[0].adapter_id = vec![99];
        assert!(request().check(absent, || Ok(changed)).is_err());
        assert!(request().check(absent, || Ok(sample())).is_ok());
    }

    #[test]
    fn separate_foreground_arguments_never_select_text_or_background() {
        let command = request().command(Path::new("fixture"));
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_str().unwrap())
            .collect();
        assert_eq!(
            args,
            [
                "--foreground",
                "--desktop-discovery-v1",
                "7",
                "192.0.2.10/24",
                "alias",
                "host",
                "--ack-plaintext"
            ]
        );
    }

    #[test]
    fn only_a_complete_private_ready_line_is_success() {
        assert!(reply(&mut &b"READY\n"[..]).is_ok());
        assert_eq!(reply(&mut &b"OCCUPIED\n"[..]), Err(EXISTING));
        for invalid in [
            "",
            "READY",
            "private\n",
            "PORT\n",
            "REJECTED\n",
            "REVOKED\n",
        ] {
            assert!(reply(&mut invalid.as_bytes()).is_err());
        }
    }

    #[test]
    fn only_the_owned_job_can_receive_stop_and_only_once() {
        let (tx, events) = mpsc::channel();
        let (stop, rx) = mpsc::channel();
        let (finish, hold) = mpsc::channel();
        let handle = thread::spawn(move || {
            hold.recv_timeout(Duration::from_secs(5)).unwrap();
            Ok(())
        });
        let mut manager = Manager {
            job: Some(Job {
                handle,
                events,
                stop,
            }),
            ..Default::default()
        };
        manager.stop();
        assert!(rx.try_recv().is_err());
        tx.send(Event::Ready).unwrap();
        manager.poll();
        assert!(manager.can_stop);
        tx.send(Event::Revoked).unwrap();
        manager.poll();
        assert_eq!(manager.notice, REVOKED);
        manager.stop();
        manager.stop();
        assert!(rx.try_recv().is_ok());
        assert!(rx.try_recv().is_err());
        finish.send(()).unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        while manager.busy() {
            assert!(Instant::now() < end);
            manager.poll();
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!manager.can_stop);
    }
}
