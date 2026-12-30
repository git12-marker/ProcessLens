//! Pure application settings schema, validation, and sensitive-value masking.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Minimum supported automatic refresh interval in milliseconds.
pub const MIN_REFRESH_INTERVAL_MS: u32 = 500;
/// Maximum supported automatic refresh interval in milliseconds.
pub const MAX_REFRESH_INTERVAL_MS: u32 = 60_000;
/// Minimum supported ancestor traversal depth.
pub const MIN_ANCESTOR_DEPTH: usize = 3;
/// Maximum supported ancestor traversal depth.
pub const MAX_ANCESTOR_DEPTH: usize = 10;

/// UI color theme preference.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ThemeSetting {
    #[default]
    Dark,
    Light,
    System,
}

/// UI row and control density preference.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DensitySetting {
    #[default]
    Compact,
    Comfortable,
}

/// Persisted application preferences matching the v0.1.2 `SettingsDto` camelCase schema.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct AppSettings {
    pub theme: ThemeSetting,
    pub density: DensitySetting,
    pub reduce_motion: bool,
    pub refresh_interval_ms: Option<u32>,
    pub start_paused: bool,
    pub ancestor_depth: usize,
    pub show_exited_children: bool,
    pub hide_sensitive_values: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemeSetting::Dark,
            density: DensitySetting::Compact,
            reduce_motion: false,
            refresh_interval_ms: Some(1_000),
            start_paused: false,
            ancestor_depth: 5,
            show_exited_children: true,
            hide_sensitive_values: false,
        }
    }
}

/// Validation failure returned by [`AppSettings::validate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SettingsError {
    #[error(
        "Refresh interval must be between {MIN_REFRESH_INTERVAL_MS} ms and {MAX_REFRESH_INTERVAL_MS} ms (or null to pause), got {0} ms."
    )]
    InvalidInterval(u32),
    #[error(
        "Ancestor depth must be between {MIN_ANCESTOR_DEPTH} and {MAX_ANCESTOR_DEPTH}, got {0}."
    )]
    InvalidAncestorDepth(usize),
}

impl AppSettings {
    /// Validates numeric bounds for refresh interval and ancestor traversal depth.
    pub fn validate(&self) -> Result<(), SettingsError> {
        if let Some(ms) = self.refresh_interval_ms
            && !(MIN_REFRESH_INTERVAL_MS..=MAX_REFRESH_INTERVAL_MS).contains(&ms)
        {
            return Err(SettingsError::InvalidInterval(ms));
        }
        if !(MIN_ANCESTOR_DEPTH..=MAX_ANCESTOR_DEPTH).contains(&self.ancestor_depth) {
            return Err(SettingsError::InvalidAncestorDepth(self.ancestor_depth));
        }
        Ok(())
    }
}

/// Category of sensitive process detail that may be masked in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SensitiveKind {
    Path,
    Command,
    User,
}

/// Masks sensitive values to match the v0.1.2 `maskSensitive` presentation rules.
pub fn mask_sensitive(input: &str, kind: SensitiveKind, hide: bool) -> String {
    if !hide || input.is_empty() {
        return input.to_string();
    }
    match kind {
        SensitiveKind::User => "[hidden user]".to_string(),
        SensitiveKind::Path => {
            let file = input
                .rsplit(['\\', '/'])
                .next()
                .filter(|segment| !segment.is_empty())
                .unwrap_or(input);
            format!("…\\{file}")
        }
        SensitiveKind::Command => "[hidden — Hide sensitive values is on]".to_string(),
    }
}
