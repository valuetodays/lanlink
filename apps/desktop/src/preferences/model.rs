//! Local display preferences only. Never deserialize network authorization.
use super::Failure;
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::path::{Component, Path};

pub(super) const LIMIT: usize = 16 * 1024;

#[derive(Clone, Copy, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Theme {
    #[default]
    Light,
    Dark,
    System,
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
    Off,
}

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Preferences {
    version: u32,
    #[serde(default)]
    pub(super) nickname: String,
    #[serde(default)]
    pub(super) device_alias: String,
    #[serde(default)]
    interface_hint: String,
    #[serde(default)]
    pub(super) theme: Theme,
    pub(super) font_size: Option<u8>,
    #[serde(default)]
    pub(super) message_alerts: bool,
    pub(super) log_level: Option<LogLevel>,
    pub(super) log_directory: Option<String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            version: 1,
            nickname: String::new(),
            device_alias: String::new(),
            interface_hint: String::new(),
            theme: Theme::Light,
            font_size: None,
            message_alerts: false,
            log_level: None,
            log_directory: None,
        }
    }
}

fn clean(value: &str, limit: usize) -> bool {
    value.trim() == value
        && value.chars().count() <= limit
        && !value.chars().any(|c| {
            c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

fn local_directory(value: &str) -> bool {
    let path = Path::new(value);
    if !clean(value, 1024) || !path.is_absolute() || path.file_name().is_none() {
        return false;
    }
    #[cfg(windows)]
    if !matches!(
        path.components().next(),
        Some(Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_))
    ) {
        return false;
    }
    !path.components().any(|part| part == Component::ParentDir)
}

// Only classify an already rejected document. Never load preferences from
// the permissive header or treat an unsupported schema as a damaged v1 file.
fn decode_failure(bytes: &[u8]) -> Failure {
    #[derive(Deserialize)]
    struct Header {
        version: u32,
    }

    let Ok(json) = std::str::from_utf8(bytes) else {
        return Failure::Invalid;
    };
    match serde_json::from_str::<Header>(json) {
        Ok(header) if header.version != 1 => Failure::Version,
        _ => Failure::Invalid,
    }
}

impl Preferences {
    pub(super) fn invalid_field(&self) -> Option<&'static str> {
        if !clean(&self.nickname, 64) {
            return Some("Check the nickname on the Profile tab.");
        }
        if !clean(&self.device_alias, 64) {
            return Some("Check the device name on the Profile tab.");
        }
        if self
            .log_directory
            .as_deref()
            .is_some_and(|p| !local_directory(p))
        {
            return Some("Check the absolute directory on the Logging tab.");
        }
        None
    }

    fn validate(&self) -> Result<(), Failure> {
        if self.version != 1 {
            return Err(Failure::Version);
        }
        if self.invalid_field().is_some()
            || !clean(&self.interface_hint, 128)
            || self.font_size.is_some_and(|n| !(12..=24).contains(&n))
        {
            return Err(Failure::Invalid);
        }
        Ok(())
    }

    pub(super) fn decode(bytes: &[u8]) -> Result<Self, Failure> {
        if bytes.len() > LIMIT {
            return Err(Failure::Invalid);
        }
        if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
            return Err(Failure::Invalid);
        }
        let value: Self = serde_json::from_slice(bytes).map_err(|_| decode_failure(bytes))?;
        value.validate()?;
        Ok(value)
    }

    pub(super) fn encode(&self) -> Result<Vec<u8>, Failure> {
        self.validate()?;
        let bytes = serde_json::to_vec_pretty(self).map_err(|_| Failure::Invalid)?;
        if bytes.len() > LIMIT {
            return Err(Failure::Invalid);
        }
        Ok(bytes)
    }

    pub(super) fn apply(&self, ctx: &egui::Context) {
        ctx.set_theme(match self.theme {
            Theme::Light => egui::ThemePreference::Light,
            Theme::Dark => egui::ThemePreference::Dark,
            Theme::System => egui::ThemePreference::System,
        });
        let mut fonts = egui::Style::default().text_styles;
        if let Some(size) = self.font_size {
            let ratio = f32::from(size) / fonts[&egui::TextStyle::Body].size;
            for font in fonts.values_mut() {
                font.size *= ratio;
            }
        }
        ctx.all_styles_mut(|style| style.text_styles.clone_from(&fonts));
    }
}

#[cfg(test)]
mod tests;
