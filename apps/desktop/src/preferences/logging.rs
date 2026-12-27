//! Per-instance defaults for the three Desktop logging workers.
use super::model::{LogLevel, Preferences};
use lanlink_core::logging::{Level, LogConfig, Logger, Role};
use lanlink_ipc::private_fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

pub(super) struct Overrides {
    pub(super) level: bool,
    pub(super) directory: bool,
}

impl Overrides {
    pub(super) fn read() -> Self {
        Self {
            level: std::env::var_os("LANLINK_LOG_LEVEL").is_some(),
            directory: std::env::var_os("LANLINK_LOG_DIR").is_some(),
        }
    }
}

#[derive(Clone, Default)]
struct Defaults {
    level: Option<LogLevel>,
    directory: Option<PathBuf>,
}

#[derive(Clone, Default)]
pub(crate) struct Output(Arc<RwLock<Defaults>>);

impl Output {
    pub(super) fn update(&self, value: &Preferences) {
        let next = Defaults {
            level: value.log_level,
            directory: value.log_directory.as_deref().map(PathBuf::from),
        };
        let mut guard = self
            .0
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = next;
    }

    pub(crate) fn logger(&self) -> io::Result<Logger> {
        self.open(LogConfig::from_env()?, Overrides::read())
    }

    fn open(&self, mut config: LogConfig, overrides: Overrides) -> io::Result<Logger> {
        let defaults = self
            .0
            .read()
            .map_err(|_| io::Error::other("logging unavailable"))?
            .clone();
        // Release the read lock before filesystem checks, creation or writes.
        if !overrides.level
            && let Some(level) = defaults.level
        {
            config.level = match level {
                LogLevel::Trace => Some(Level::Trace),
                LogLevel::Debug => Some(Level::Debug),
                LogLevel::Info => Some(Level::Info),
                LogLevel::Warn => Some(Level::Warn),
                LogLevel::Error => Some(Level::Error),
                LogLevel::Off => None,
            };
        }
        if config.level.is_some()
            && !overrides.directory
            && let Some(path) = defaults.directory
        {
            ensure_private(&path)?;
            config.directory = path;
        }
        Logger::new(config, Role::Desktop)
    }
}

fn ensure_private(path: &Path) -> io::Result<()> {
    match private_fs::verify_directory(path) {
        Ok(()) => return Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    // Startup queries can race to create the same leaf. Verify the winner.
    match private_fs::create_directory(path) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    private_fs::verify_directory(path)
}

#[cfg(test)]
mod tests;
