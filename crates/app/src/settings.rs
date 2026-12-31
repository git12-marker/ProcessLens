use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::dto::{ApiError, SettingsDto};

pub const SETTINGS_FILE_NAME: &str = "settings.json";

static SETTINGS_IO_LOCK: Mutex<()> = Mutex::new(());
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn unique_sibling_path(path: &Path, suffix: &str) -> PathBuf {
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(SETTINGS_FILE_NAME);
    path.with_file_name(format!("{file_name}.{pid}.{seq}.{suffix}"))
}

fn replace_file_safely(tmp_path: &Path, target_path: &Path) -> std::io::Result<()> {
    if fs::rename(tmp_path, target_path).is_ok() {
        return Ok(());
    }
    if !target_path.exists() {
        return fs::rename(tmp_path, target_path);
    }
    let backup_path = unique_sibling_path(target_path, "bak");
    fs::rename(target_path, &backup_path)?;
    match fs::rename(tmp_path, target_path) {
        Ok(()) => {
            let _ = fs::remove_file(&backup_path);
            Ok(())
        }
        Err(err) => {
            // Restore original file so settings are never lost on a failed replacement.
            let _ = fs::rename(&backup_path, target_path);
            Err(err)
        }
    }
}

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

/// Validate and persist settings safely via serialized unique temp file + backup-preserving replace.
pub fn save_to_path(path: &Path, settings: &SettingsDto) -> Result<SettingsDto, ApiError> {
    settings.validate()?;
    let json = serde_json::to_string_pretty(settings).map_err(|err| {
        ApiError::new(
            "settings_serialize_error",
            format!("Failed to serialize settings: {err}"),
        )
    })?;

    let _guard = SETTINGS_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            ApiError::new(
                "settings_io_error",
                format!("Failed to create settings directory: {err}"),
            )
        })?;
    }

    let tmp_path = unique_sibling_path(path, "tmp");
    let write_res = File::create(&tmp_path).and_then(|mut file| {
        file.write_all(json.as_bytes())?;
        file.sync_all()
    });
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(ApiError::new(
            "settings_io_error",
            format!("Failed to write settings file: {err}"),
        ));
    }

    replace_file_safely(&tmp_path, path).map_err(|err| {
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
    let _guard = SETTINGS_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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

    #[test]
    fn concurrent_saves_preserve_valid_settings_without_leftover_temp_files() {
        let dir = env::temp_dir().join(format!(
            "processlens_settings_concurrent_{}",
            std::process::id()
        ));
        let path = dir.join(SETTINGS_FILE_NAME);
        let _ = fs::remove_dir_all(&dir);

        let handles: Vec<_> = (0..6)
            .map(|i| {
                let p = path.clone();
                std::thread::spawn(move || {
                    for j in 0..5 {
                        let dto = SettingsDto {
                            ancestor_depth: 3 + ((i + j) % 8),
                            reduce_motion: (i + j) % 2 == 0,
                            ..SettingsDto::default()
                        };
                        save_to_path(&p, &dto).expect("concurrent save should succeed");
                    }
                })
            })
            .collect();

        for h in handles {
            h.join().expect("saver thread panicked");
        }

        let loaded = load_from_path(&path);
        assert!(loaded.validate().is_ok());
        assert!(path.exists());

        let leftovers: Vec<_> = fs::read_dir(&dir)
            .expect("read settings dir")
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name() != SETTINGS_FILE_NAME)
            .collect();
        assert!(
            leftovers.is_empty(),
            "leftover temp/backup files: {leftovers:?}"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_replace_restores_original_settings() {
        let dir = env::temp_dir().join(format!(
            "processlens_settings_restore_{}",
            std::process::id()
        ));
        let path = dir.join(SETTINGS_FILE_NAME);
        let _ = fs::remove_dir_all(&dir);

        let original = SettingsDto {
            theme: ThemeSetting::Light,
            ancestor_depth: 8,
            ..SettingsDto::default()
        };
        save_to_path(&path, &original).expect("initial save should succeed");

        // Pointing at a nonexistent temp source forces replacement to fail; original must survive.
        let missing_tmp = dir.join("missing.tmp");
        let err = replace_file_safely(&missing_tmp, &path);
        assert!(err.is_err());
        assert_eq!(load_from_path(&path), original);

        let _ = fs::remove_dir_all(&dir);
    }
}
