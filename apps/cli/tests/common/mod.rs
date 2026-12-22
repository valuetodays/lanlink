use std::fs::{self, File};
use std::io;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static NEXT: AtomicU64 = AtomicU64::new(0);
const PROCESS_TIMEOUT: Duration = Duration::from_secs(10);

pub struct Temp(pub PathBuf);

impl Temp {
    pub fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("test clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "lanlink-cli-test-{}-{stamp}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("temporary directory");
        Self(path)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn isolated(temp: &Temp) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_lanlink"));
    command
        .env("LANLINK_LOG_DIR", &temp.0)
        .env("LANLINK_LOG_LEVEL", "INFO")
        .env_remove("LANLINK_LOG_MAX_FILE_BYTES")
        .env_remove("LANLINK_LOG_MAX_TOTAL_BYTES")
        .env_remove("LANLINK_LOG_RETENTION_DAYS");
    command
}

// Capture to independent files so a full pipe cannot block the child.
pub struct Running {
    child: Child,
    capture: Temp,
    started: Instant,
}

impl Running {
    pub fn start(command: &mut Command) -> io::Result<Self> {
        let capture = Temp::new();
        let child = command
            .stdin(Stdio::null())
            .stdout(File::create(capture.0.join("stdout"))?)
            .stderr(File::create(capture.0.join("stderr"))?)
            .spawn()?;
        Ok(Self {
            child,
            capture,
            started: Instant::now(),
        })
    }

    pub fn finish(self) -> io::Result<Output> {
        self.finish_with_timeout(PROCESS_TIMEOUT)
    }

    pub fn finish_with_timeout(mut self, timeout: Duration) -> io::Result<Output> {
        loop {
            if let Some(status) = self.child.try_wait()? {
                return Ok(Output {
                    status,
                    stdout: fs::read(self.capture.0.join("stdout"))?,
                    stderr: fs::read(self.capture.0.join("stderr"))?,
                });
            }
            if self.started.elapsed() >= timeout {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "test child exceeded deadline",
                ));
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

pub fn output(command: &mut Command) -> Output {
    Running::start(command)
        .expect("start test child")
        .finish()
        .expect("finish test child")
}

pub fn invoke(args: &[&str]) -> Output {
    let temp = Temp::new();
    output(isolated(&temp).args(args))
}
