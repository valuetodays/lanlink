//! Synchronous, bounded, process-safe diagnostic file logging.
use std::env;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};
use time::format_description::well_known::Rfc3339;
use time::{Date, Month, OffsetDateTime};

const LOCK_TIMEOUT: Duration = Duration::from_secs(2);
const LOCK_FILE: &str = ".lanlink.lock";
const MIB: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Level {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    fn label(self) -> &'static str {
        match self {
            Self::Trace => "TRACE",
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }

    fn parse(value: &str) -> io::Result<Option<Self>> {
        match value.to_ascii_uppercase().as_str() {
            "TRACE" => Ok(Some(Self::Trace)),
            "DEBUG" => Ok(Some(Self::Debug)),
            "INFO" => Ok(Some(Self::Info)),
            "WARN" => Ok(Some(Self::Warn)),
            "ERROR" => Ok(Some(Self::Error)),
            "OFF" => Ok(None),
            _ => Err(invalid("invalid LANLINK_LOG_LEVEL")),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    Cli,
    Daemon,
    Desktop,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Self::Cli => "cli",
            Self::Daemon => "daemon",
            Self::Desktop => "desktop",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "cli" => Some(Self::Cli),
            "daemon" => Some(Self::Daemon),
            "desktop" => Some(Self::Desktop),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct LogConfig {
    pub directory: PathBuf,
    pub level: Option<Level>,
    pub max_file_bytes: u64,
    pub max_total_bytes: u64,
    pub retention_days: u32,
}

impl LogConfig {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            level: Some(Level::Info),
            max_file_bytes: 10 * MIB,
            max_total_bytes: 200 * MIB,
            retention_days: 14,
        }
    }

    pub fn from_env() -> io::Result<Self> {
        let level = match env::var("LANLINK_LOG_LEVEL") {
            Ok(value) => Level::parse(&value)?,
            Err(env::VarError::NotPresent) => Some(Level::Info),
            Err(_) => return Err(invalid("invalid LANLINK_LOG_LEVEL")),
        };
        let directory = match env::var_os("LANLINK_LOG_DIR") {
            Some(value) => PathBuf::from(value),
            None if level.is_none() => PathBuf::new(),
            None => default_directory()?,
        };
        let mut config = Self::new(directory);
        config.level = level;
        config.max_file_bytes = env_number("LANLINK_LOG_MAX_FILE_BYTES", config.max_file_bytes)?;
        config.max_total_bytes = env_number("LANLINK_LOG_MAX_TOTAL_BYTES", config.max_total_bytes)?;
        config.retention_days = env_number("LANLINK_LOG_RETENTION_DAYS", config.retention_days)?;
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> io::Result<()> {
        if self.level.is_some() && !self.directory.is_absolute() {
            return Err(invalid("log directory must be absolute"));
        }
        if self.max_file_bytes == 0
            || self.max_total_bytes < self.max_file_bytes
            || self.retention_days == 0
        {
            return Err(invalid("invalid log retention or size limits"));
        }
        Ok(())
    }
}

fn env_number<T: std::str::FromStr>(name: &'static str, default: T) -> io::Result<T> {
    match env::var(name) {
        Ok(value) => value.parse().map_err(|_| invalid(name)),
        Err(env::VarError::NotPresent) => Ok(default),
        Err(_) => Err(invalid(name)),
    }
}

fn default_directory() -> io::Result<PathBuf> {
    #[cfg(windows)]
    {
        env::var_os("LOCALAPPDATA")
            .map(|value| PathBuf::from(value).join("LanLink").join("logs"))
            .ok_or_else(|| invalid("LOCALAPPDATA is unavailable"))
    }
    #[cfg(not(windows))]
    {
        if let Some(state) = env::var_os("XDG_STATE_HOME") {
            let path = PathBuf::from(state);
            if path.is_absolute() {
                return Ok(path.join("lanlink").join("logs"));
            }
        }
        env::var_os("HOME")
            .map(|value| PathBuf::from(value).join(".local/state/lanlink/logs"))
            .ok_or_else(|| invalid("HOME is unavailable"))
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

/// Only stable event labels and numeric diagnostic metadata are accepted.
/// Never use message text, secrets, peer addresses or paths as event labels.
pub struct Event {
    pub level: Level,
    pub component: &'static str,
    pub name: &'static str,
    pub request_id: Option<u64>,
    pub result: Option<u8>,
    pub elapsed: Option<Duration>,
}

pub struct Logger {
    config: LogConfig,
    role: Role,
}

impl Logger {
    pub fn new(config: LogConfig, role: Role) -> io::Result<Self> {
        config.validate()?;
        if config.level.is_some() {
            create_directory(&config.directory)?;
        }
        Ok(Self { config, role })
    }

    pub fn record(&self, event: Event) -> io::Result<()> {
        self.record_at(event, OffsetDateTime::now_utc())
    }

    // Synchronous writes and flush make failures visible to every caller.
    // The injected timestamp also allows deterministic rolling tests.
    fn record_at(&self, event: Event, now: OffsetDateTime) -> io::Result<()> {
        if self
            .config
            .level
            .is_none_or(|minimum| event.level < minimum)
        {
            return Ok(());
        }
        if !valid_label(event.component) || !valid_label(event.name) {
            return Err(invalid("invalid diagnostic event label"));
        }
        let now = now.to_offset(time::UtcOffset::UTC);
        let timestamp = now
            .format(&Rfc3339)
            .map_err(|_| invalid("invalid diagnostic timestamp"))?;
        let request = event
            .request_id
            .map_or_else(|| "-".to_owned(), |id| id.to_string());
        let result = event
            .result
            .map_or_else(|| "-".to_owned(), |code| code.to_string());
        let elapsed = event
            .elapsed
            .map_or_else(|| "-".to_owned(), |value| value.as_millis().to_string());
        let build = if event.name == "started" {
            format!(
                " commit={} tag={} target={} profile={}",
                crate::BUILD_COMMIT,
                crate::BUILD_TAG,
                crate::BUILD_TARGET,
                crate::BUILD_PROFILE
            )
        } else {
            String::new()
        };
        let line = format!(
            "{} {} [{}] role={} pid={} version={} event={} request_id={} result={} elapsed_ms={}{}\n",
            timestamp,
            event.level.label(),
            event.component,
            self.role.name(),
            std::process::id(),
            crate::VERSION,
            event.name,
            request,
            result,
            elapsed,
            build
        );
        let len = line.len() as u64;
        if len > self.config.max_file_bytes {
            return Err(invalid("log event exceeds file size limit"));
        }
        let day = now.date();
        let _lock = acquire_lock(&self.config.directory)?;
        let mut entries = scan(&self.config.directory)?;
        entries.sort_by_key(|entry| (entry.day, entry.sequence, entry.role.name()));
        let mut retained = Vec::new();
        for entry in entries {
            if i64::from(day.to_julian_day()) - i64::from(entry.day.to_julian_day())
                >= i64::from(self.config.retention_days)
            {
                fs::remove_file(entry.path)?;
            } else {
                retained.push(entry);
            }
        }
        let mut total = retained.iter().try_fold(0u64, |sum, entry| {
            sum.checked_add(entry.len)
                .ok_or_else(|| invalid("log size overflow"))
        })?;
        let mut first = 0;
        while total > self.config.max_total_bytes - len {
            let entry = &retained[first];
            fs::remove_file(&entry.path)?;
            total -= entry.len;
            first += 1;
        }
        let active = retained[first..]
            .iter()
            .filter(|entry| entry.day == day && entry.role == self.role)
            .max_by_key(|entry| entry.sequence);
        let mut file = match active {
            Some(entry) if entry.len <= self.config.max_file_bytes - len => {
                private_options().append(true).open(&entry.path)?
            }
            other => {
                let sequence = match other {
                    Some(entry) => entry
                        .sequence
                        .checked_add(1)
                        .ok_or_else(|| invalid("log sequence exhausted"))?,
                    None => 0,
                };
                let path = self
                    .config
                    .directory
                    .join(filename(self.role, day, sequence));
                private_options().write(true).create_new(true).open(path)?
            }
        };
        file.write_all(line.as_bytes())?;
        file.flush()
    }
}

fn valid_label(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

fn create_directory(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

fn private_options() -> OpenOptions {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut options = OpenOptions::new();
        options.mode(0o600);
        options
    }
    #[cfg(not(unix))]
    {
        OpenOptions::new()
    }
}

fn acquire_lock(directory: &Path) -> io::Result<File> {
    let path = directory.join(LOCK_FILE);
    match fs::symlink_metadata(&path) {
        Ok(meta) if !meta.file_type().is_file() => return Err(invalid("invalid log lock file")),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let lock = private_options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    let start = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(TryLockError::WouldBlock) if start.elapsed() < LOCK_TIMEOUT => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(TryLockError::WouldBlock) => {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "log lock timed out",
                ));
            }
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
}

struct Entry {
    path: PathBuf,
    role: Role,
    day: Date,
    sequence: u32,
    len: u64,
}

fn filename(role: Role, day: Date, sequence: u32) -> String {
    format!("lanlink-{}-{day}-{sequence:08}.log", role.name())
}

fn parse_name(name: &str) -> Option<(Role, Date, u32)> {
    let body = name.strip_prefix("lanlink-")?.strip_suffix(".log")?;
    let (role, rest) = body.split_once('-')?;
    let role = Role::parse(role)?;
    let (day, sequence) = rest.rsplit_once('-')?;
    let sequence: u32 = sequence.parse().ok()?;
    let mut parts = day.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u8 = parts.next()?.parse().ok()?;
    let day: u8 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let date = Date::from_calendar_date(year, Month::try_from(month).ok()?, day).ok()?;
    if filename(role, date, sequence) != name {
        return None;
    }
    Some((role, date, sequence))
}

fn scan(directory: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for item in fs::read_dir(directory)? {
        let item = item?;
        if !item.file_type()?.is_file() {
            continue;
        }
        let name = item.file_name();
        let Some((role, day, sequence)) = name.to_str().and_then(parse_name) else {
            continue;
        };
        entries.push(Entry {
            path: item.path(),
            role,
            day,
            sequence,
            len: item.metadata()?.len(),
        });
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            let path = env::temp_dir().join(format!(
                "lanlink-log-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).expect("test directory");
            Self(path)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn evt(level: Level) -> Event {
        Event {
            level,
            component: "core",
            name: "test_event",
            request_id: Some(42),
            result: Some(0),
            elapsed: Some(Duration::from_millis(1)),
        }
    }

    fn at(day: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_700_000_000 + day * 86_400).expect("valid test date")
    }

    #[test]
    fn utf8_timestamp_level_and_flush() {
        let temp = Temp::new();
        let logger = Logger::new(LogConfig::new(temp.0.clone()), Role::Cli).expect("logger");
        logger
            .record_at(evt(Level::Debug), at(0))
            .expect("filtered");
        assert!(scan(&temp.0).expect("scan").is_empty());
        logger.record_at(evt(Level::Info), at(0)).expect("record");
        let entries = scan(&temp.0).expect("scan");
        assert_eq!(entries.len(), 1);
        let text = fs::read_to_string(&entries[0].path).expect("UTF-8 log");
        assert!(text.starts_with("2023-11-"));
        assert!(text.contains("Z INFO [core]"));
        assert!(text.contains("request_id=42 result=0 elapsed_ms=1"));
        assert!(!text.contains("DEBUG"));
        assert_eq!(text.lines().count(), 1);
    }

    #[test]
    fn rotates_by_size_then_date_and_prunes_old_days() {
        let temp = Temp::new();
        let mut config = LogConfig::new(temp.0.clone());
        config.max_file_bytes = 200;
        config.max_total_bytes = 1000;
        config.retention_days = 2;
        let logger = Logger::new(config, Role::Cli).expect("logger");
        logger.record_at(evt(Level::Info), at(0)).expect("record");
        logger.record_at(evt(Level::Info), at(0)).expect("rotate");
        assert_eq!(scan(&temp.0).expect("scan").len(), 2);
        logger
            .record_at(evt(Level::Info), at(1))
            .expect("daily rotation");
        assert_eq!(scan(&temp.0).expect("scan").len(), 3);
        logger
            .record_at(evt(Level::Info), at(2))
            .expect("prune expired");
        let entries = scan(&temp.0).expect("scan");
        assert_eq!(entries.len(), 2);
        assert!(
            entries
                .iter()
                .all(|entry| entry.len <= 200 && entry.day >= at(1).date())
        );
    }

    #[test]
    fn budget_is_shared_across_roles_and_ignores_unrelated_files() {
        let temp = Temp::new();
        fs::write(temp.0.join("unrelated.log"), "keep").expect("unrelated file");
        let mut config = LogConfig::new(temp.0.clone());
        config.max_file_bytes = 200;
        config.max_total_bytes = 200;
        let cli = Logger::new(config.clone(), Role::Cli).expect("logger");
        let daemon = Logger::new(config, Role::Daemon).expect("logger");
        cli.record_at(evt(Level::Info), at(0)).expect("CLI log");
        daemon
            .record_at(evt(Level::Info), at(1))
            .expect("daemon log");
        daemon.record_at(evt(Level::Info), at(1)).expect("budget");
        let entries = scan(&temp.0).expect("scan");
        assert!(entries.iter().map(|entry| entry.len).sum::<u64>() <= 200);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].role, Role::Daemon);
        assert_eq!(
            fs::read_to_string(temp.0.join("unrelated.log")).expect("read"),
            "keep"
        );
    }

    #[test]
    fn off_and_invalid_label_never_emit() {
        let temp = Temp::new();
        let mut config = LogConfig::new(temp.0.clone());
        config.level = None;
        let logger = Logger::new(config, Role::Cli).expect("logger");
        logger
            .record_at(evt(Level::Error), at(0))
            .expect("disabled");
        assert!(scan(&temp.0).expect("scan").is_empty());
        let logger = Logger::new(LogConfig::new(temp.0.clone()), Role::Cli).expect("logger");
        let mut event = evt(Level::Info);
        event.name = "bad\nforged";
        assert_eq!(
            logger.record_at(event, at(0)).expect_err("invalid").kind(),
            io::ErrorKind::InvalidInput
        );
        assert!(scan(&temp.0).expect("scan").is_empty());
    }

    #[test]
    fn oversize_event_and_unwritable_directory_return_errors() {
        let temp = Temp::new();
        let mut config = LogConfig::new(temp.0.clone());
        config.max_file_bytes = 8;
        config.max_total_bytes = 8;
        let logger = Logger::new(config, Role::Cli).expect("logger");
        assert!(logger.record_at(evt(Level::Info), at(0)).is_err());
        let not_directory = temp.0.join("not-directory");
        fs::write(&not_directory, "synthetic").expect("file");
        assert!(Logger::new(LogConfig::new(not_directory), Role::Cli).is_err());
        assert!(scan(&temp.0).expect("scan").is_empty());
    }

    #[test]
    fn write_failure_after_initialization_is_returned() {
        let temp = Temp::new();
        let logger = Logger::new(LogConfig::new(temp.0.clone()), Role::Cli).expect("logger");
        fs::create_dir(temp.0.join(LOCK_FILE)).expect("block log lock path");
        assert!(logger.record_at(evt(Level::Info), at(0)).is_err());
        assert!(scan(&temp.0).expect("scan").is_empty());
    }

    #[test]
    fn rejects_noncanonical_names() {
        assert!(parse_name("lanlink-cli-2026-12-22-00000000.log").is_some());
        assert!(parse_name("lanlink-cli-2026-12-22-0.log").is_none());
        assert!(parse_name("lanlink-other-2026-12-22-00000000.log").is_none());
        assert!(parse_name("lanlink-cli-2026-02-30-00000000.log").is_none());
    }

    #[test]
    fn lock_contention_is_bounded() {
        let temp = Temp::new();
        let lock = acquire_lock(&temp.0).expect("first lock");
        let error = acquire_lock(&temp.0).expect_err("lock timeout");
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        drop(lock);
        acquire_lock(&temp.0).expect("released lock");
    }
}
