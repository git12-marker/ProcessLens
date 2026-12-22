use processlens_core::{
    Capabilities, ProcessRecord, SnapshotDiff, TimestampMs,
};
use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 1;
pub const MIN_REFRESH_INTERVAL_MS: u32 = 500;
pub const MAX_REFRESH_INTERVAL_MS: u32 = 60_000;
pub const MIN_ANCESTOR_DEPTH: usize = 3;
pub const MAX_ANCESTOR_DEPTH: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApiError {
    pub code: String,
    pub message: String,
}

impl ApiError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MonitoringDto {
    pub interval_ms: Option<u32>,
    pub paused: bool,
    pub last_sampled_at_ms: Option<TimestampMs>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotDto {
    pub schema_version: u32,
    pub seq: u64,
    pub sampled_at_ms: TimestampMs,
    pub monitoring_started_at_ms: TimestampMs,
    pub rows: Vec<ProcessRecord>,
    pub capabilities: Capabilities,
    pub monitoring: MonitoringDto,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TickDiffDto {
    pub schema_version: u32,
    pub seq: u64,
    pub sampled_at_ms: TimestampMs,
    pub payload_bytes: usize,
    pub sample_duration_ms: u64,
    pub diff: SnapshotDiff,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ThemeSetting {
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DensitySetting {
    Compact,
    Comfortable,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SettingsDto {
    pub theme: ThemeSetting,
    pub density: DensitySetting,
    pub reduce_motion: bool,
    pub refresh_interval_ms: Option<u32>,
    pub start_paused: bool,
    pub ancestor_depth: usize,
    pub show_exited_children: bool,
    pub hide_sensitive_values: bool,
}

impl Default for SettingsDto {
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

pub fn validate_refresh_interval(interval_ms: Option<u32>) -> Result<(), ApiError> {
    if let Some(ms) = interval_ms
        && !(MIN_REFRESH_INTERVAL_MS..=MAX_REFRESH_INTERVAL_MS).contains(&ms)
    {
        return Err(ApiError::new(
            "invalid_interval",
            format!(
                "Refresh interval must be between {MIN_REFRESH_INTERVAL_MS} ms and {MAX_REFRESH_INTERVAL_MS} ms (or null to pause)."
            ),
        ));
    }
    Ok(())
}

impl SettingsDto {
    pub fn validate(&self) -> Result<(), ApiError> {
        validate_refresh_interval(self.refresh_interval_ms)?;
        if !(MIN_ANCESTOR_DEPTH..=MAX_ANCESTOR_DEPTH).contains(&self.ancestor_depth) {
            return Err(ApiError::new(
                "invalid_ancestor_depth",
                format!(
                    "Ancestor depth must be between {MIN_ANCESTOR_DEPTH} and {MAX_ANCESTOR_DEPTH}."
                ),
            ));
        }
        Ok(())
    }
}
