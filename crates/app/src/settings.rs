use std::fs;
use std::path::Path;

use crate::dto::{ApiError, SettingsDto};

pub const SETTINGS_FILE_NAME: &str = "settings.json";

/// Load settings from disk. Missing or unreadable files fall back cleanly to defaults.
/// Never stores process data — only user UI preferences.
pub fn load_from_path(path: &Path) -> SettingsDto {
    let Ok(raw) = fs::read_to_string(path) else {
        return SettingsDto::default();
    };
    let Ok(parsed) = serde_json::from_str::<SettingsDto>(&raw) else {
        return SettingsDto::default();
    };
    if parsed.validate().is_ok() {
        parsed
    } else {
        SettingsDto::default()
    }
}

/// Validate and persist settings atomically via temp file + rename.
pub fn save_to_path(path: &Path, settings: &SettingsDto) -> Result<SettingsDto, ApiError> {
    settings.validate()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            ApiError::new(
                "settings_io_error",
                format!("Failed to create settings directory: {err}"),
            )
        })?;
    }
    let json = serde_json::to_string_pretty(settings).map_err(|err| {
        ApiError::new(
            "settings_serialize_error",
            format!("Failed to serialize settings: {err}"),
        )
    })?;
    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, json).map_err(|err| {
        ApiError::new(
            "settings_io_error",
            format!("Failed to write settings file: {err}"),
        )
    })?;
    // On Windows, rename fails if destination already exists on some filesystems,
    // so remove the old file first only after temp write succeeded.
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp_path, path).map_err(|err| {
        let _ = fs::remove_file(&tmp_path);
        ApiError::new(
            "settings_io_error",
            format!("Failed to finalize settings file: {err}"),
        )
    })?;
    Ok(settings.clone())
}

pub fn reset_at_path(path: &Path) -> Result<SettingsDto, ApiError> {
    let defaults = SettingsDto::default();
    if path.exists() {
        fs::remove_file(path).map_err(|err| {
            ApiError::new(
                "settings_io_error",
                format!("Failed to remove settings file: {err}"),
            )
        })?;
    }
    Ok(defaults)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::{DensitySetting, ThemeSetting};
    use std::env;

    #[test]
    fn settings_round_trip_and_reset() {
        let dir = env::temp_dir().join(format!("processlens_settings_test_{}", std::process::id()));
        let path = dir.join(SETTINGS_FILE_NAME);
        let _ = fs::remove_dir_all(&dir);

        // Missing file returns defaults
        let initial = load_from_path(&path);
        assert_eq!(initial, SettingsDto::default());

        let custom = SettingsDto {
            theme: ThemeSetting::Light,
            density: DensitySetting::Comfortable,
            reduce_motion: true,
            refresh_interval_ms: Some(2_000),
            start_paused: true,
            ancestor_depth: 7,
            show_exited_children: false,
            hide_sensitive_values: true,
        };
        save_to_path(&path, &custom).expect("save should succeed");
        let loaded = load_from_path(&path);
        assert_eq!(loaded, custom);

        let reset = reset_at_path(&path).expect("reset should succeed");
        assert_eq!(reset, SettingsDto::default());
        assert!(!path.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_settings_are_rejected() {
        let mut bad = SettingsDto {
            refresh_interval_ms: Some(100),
            ..SettingsDto::default()
        };
        assert_eq!(bad.validate().unwrap_err().code, "invalid_interval");

        bad.refresh_interval_ms = Some(999_999);
        assert_eq!(bad.validate().unwrap_err().code, "invalid_interval");

        bad.refresh_interval_ms = Some(1_000);
        bad.ancestor_depth = 1;
        assert_eq!(bad.validate().unwrap_err().code, "invalid_ancestor_depth");

        bad.ancestor_depth = 50;
        assert_eq!(bad.validate().unwrap_err().code, "invalid_ancestor_depth");
    }
}
