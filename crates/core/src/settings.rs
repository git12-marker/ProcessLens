//! Pure application settings schema, validation, and sensitive-value masking.

use crate::layout::GraphLayoutMode;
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
/// Minimum supported Process Graph Inspector width in logical pixels.
pub const MIN_INSPECTOR_WIDTH_PX: u16 = 300;
/// Maximum supported Process Graph Inspector width in logical pixels.
pub const MAX_INSPECTOR_WIDTH_PX: u16 = 520;
/// Default Process Graph Inspector width in logical pixels.
pub const DEFAULT_INSPECTOR_WIDTH_PX: u16 = 380;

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

/// Active presentation mode inside the Process Graph left pane.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum GraphViewMode {
    #[default]
    Canvas,
    Outline,
}

/// Persisted Process Graph workspace preferences.
///
/// Layer filters and pan/zoom lock are intentionally excluded so hidden layers
/// cannot silently carry over across launches.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct GraphPreferences {
    pub layout_mode: GraphLayoutMode,
    pub view_mode: GraphViewMode,
    pub show_minimap: bool,
    pub inspector_open: bool,
    pub inspector_width_px: u16,
    pub hint_dismissed: bool,
}

impl Default for GraphPreferences {
    fn default() -> Self {
        Self {
            layout_mode: GraphLayoutMode::Standard,
            view_mode: GraphViewMode::Canvas,
            show_minimap: true,
            inspector_open: true,
            inspector_width_px: DEFAULT_INSPECTOR_WIDTH_PX,
            hint_dismissed: false,
        }
    }
}

impl GraphPreferences {
    /// Returns `true` when all graph preferences match [`Self::default`].
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Persisted application preferences (camelCase `settings.json` schema).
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
    #[serde(default, skip_serializing_if = "GraphPreferences::is_default")]
    pub graph: GraphPreferences,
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
            graph: GraphPreferences::default(),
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
    #[error(
        "Inspector width must be between {MIN_INSPECTOR_WIDTH_PX} px and {MAX_INSPECTOR_WIDTH_PX} px, got {0} px."
    )]
    InvalidInspectorWidth(u16),
}

impl AppSettings {
    /// Validates numeric bounds for refresh interval, ancestor depth, and inspector width.
    pub fn validate(&self) -> Result<(), SettingsError> {
        if let Some(ms) = self.refresh_interval_ms
            && !(MIN_REFRESH_INTERVAL_MS..=MAX_REFRESH_INTERVAL_MS).contains(&ms)
        {
            return Err(SettingsError::InvalidInterval(ms));
        }
        if !(MIN_ANCESTOR_DEPTH..=MAX_ANCESTOR_DEPTH).contains(&self.ancestor_depth) {
            return Err(SettingsError::InvalidAncestorDepth(self.ancestor_depth));
        }
        if !(MIN_INSPECTOR_WIDTH_PX..=MAX_INSPECTOR_WIDTH_PX)
            .contains(&self.graph.inspector_width_px)
        {
            return Err(SettingsError::InvalidInspectorWidth(
                self.graph.inspector_width_px,
            ));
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

/// Masks sensitive process values (paths, command lines, and usernames) when `hide` is `true`.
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
