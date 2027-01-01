//! Atomic settings persistence backed by `settings.json`.

use std::fs::{self, File};
#[cfg(test)]
use std::io::ErrorKind;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use processlens_core::AppSettings;

/// Canonical settings filename shared with ProcessLens v0.1.2.
pub const SETTINGS_FILE_NAME: &str = "settings.json";

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Loads settings from `path`, falling back to defaults without modifying disk.
///
/// Missing, unreadable, corrupt, or out-of-range files all return
/// [`AppSettings::default`] while leaving the file untouched on disk.
pub fn load_from_path(path: &Path) -> AppSettings {
    let Ok(raw) = fs::read_to_string(path) else {
        return AppSettings::default();
    };
    let Ok(parsed) = serde_json::from_str::<AppSettings>(&raw) else {
        return AppSettings::default();
    };
    if parsed.validate().is_ok() {
        parsed
    } else {
        AppSettings::default()
    }
}

/// Validates and atomically persists `settings` to `path`.
///
/// Writes to a unique sibling temp file (`<stem>.<pid>.<counter>.tmp`), flushes
/// via `sync_all()`, and atomically replaces the destination.
pub fn save_to_path(path: &Path, settings: &AppSettings) -> Result<AppSettings, String> {
    settings.validate().map_err(|err| err.to_string())?;
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Failed to create settings directory: {err}"))?;
    }

    let json = serde_json::to_string_pretty(settings)
        .map_err(|err| format!("Failed to serialize settings: {err}"))?;
    let tmp_path = unique_temp_path(path);

    let write_res = (|| -> std::io::Result<()> {
        let mut file = File::create(&tmp_path)?;
        file.write_all(json.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed to write temporary settings file: {err}"));
    }

    if let Err(err) = replace_file_atomic(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed to finalize settings file: {err}"));
    }

    Ok(settings.clone())
}

/// Deletes the persisted settings file at `path` (if present) and returns defaults.
#[cfg(test)]
pub fn reset_at_path(path: &Path) -> Result<AppSettings, String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(AppSettings::default()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(AppSettings::default()),
        Err(err) => Err(format!("Failed to remove settings file: {err}")),
    }
}

fn unique_temp_path(path: &Path) -> PathBuf {
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("settings");
    let filename = format!("{stem}.{pid}.{seq}.tmp");
    match path.parent().filter(|p| !p.as_os_str().is_empty()) {
        Some(parent) => parent.join(filename),
        None => PathBuf::from(filename),
    }
}

#[cfg(windows)]
fn replace_file_atomic(tmp_path: &Path, dest_path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW, REPLACEFILE_WRITE_THROUGH,
        ReplaceFileW,
    };
    use windows::core::PCWSTR;

    let tmp_wide: Vec<u16> = tmp_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let dest_wide: Vec<u16> = dest_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    if dest_path.exists() {
        let replace_res = unsafe {
            ReplaceFileW(
                PCWSTR(dest_wide.as_ptr()),
                PCWSTR(tmp_wide.as_ptr()),
                PCWSTR::null(),
                REPLACEFILE_WRITE_THROUGH,
                None,
                None,
            )
        };
        if replace_res.is_ok() {
            return Ok(());
        }
    }

    unsafe {
        MoveFileExW(
            PCWSTR(tmp_wide.as_ptr()),
            PCWSTR(dest_wide.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|err| err.to_string())
}

#[cfg(not(windows))]
fn replace_file_atomic(tmp_path: &Path, dest_path: &Path) -> Result<(), String> {
    fs::rename(tmp_path, dest_path).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use processlens_core::{DensitySetting, ThemeSetting};
    use std::sync::atomic::{AtomicU64, Ordering};

    fn unique_test_dir(name: &str) -> std::path::PathBuf {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "processlens_native_{name}_{}_{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn persistence_migration_matrix() {
        let dir = unique_test_dir("migration");
        let path = dir.join(SETTINGS_FILE_NAME);

        // Missing file -> defaults
        assert_eq!(load_from_path(&path), AppSettings::default());

        // Verbatim v0.1.2 fixture loads identically to defaults
        let fixture = include_str!("../../core/tests/fixtures/settings_v012.json");
        fs::write(&path, fixture).expect("write v0.1.2 fixture");
        assert_eq!(load_from_path(&path), AppSettings::default());

        // Partial JSON fills missing fields with defaults
        fs::write(&path, r#"{"theme":"light","ancestorDepth":8}"#).expect("write partial json");
        let loaded_partial = load_from_path(&path);
        assert_eq!(loaded_partial.theme, ThemeSetting::Light);
        assert_eq!(loaded_partial.ancestor_depth, 8);
        assert_eq!(loaded_partial.density, DensitySetting::Compact);
        assert_eq!(loaded_partial.refresh_interval_ms, Some(1_000));
        assert!(loaded_partial.show_exited_children);

        // Unknown extra keys are ignored
        let with_unknown =
            r#"{"theme":"system","futureFlag":true,"nested":{"a":1},"density":"comfortable"}"#;
        fs::write(&path, with_unknown).expect("write json with unknown keys");
        let loaded_unknown = load_from_path(&path);
        assert_eq!(loaded_unknown.theme, ThemeSetting::System);
        assert_eq!(loaded_unknown.density, DensitySetting::Comfortable);
        assert_eq!(loaded_unknown.ancestor_depth, 5);

        // Out-of-range values fall back to defaults without modifying disk file
        let out_of_range = r#"{"refreshIntervalMs":100,"ancestorDepth":99}"#;
        fs::write(&path, out_of_range).expect("write out-of-range json");
        assert_eq!(load_from_path(&path), AppSettings::default());
        assert_eq!(
            fs::read_to_string(&path).expect("re-read out-of-range file"),
            out_of_range
        );

        // Corrupt JSON falls back to defaults without clobbering disk file
        let corrupt = "{not valid json";
        fs::write(&path, corrupt).expect("write corrupt json");
        assert_eq!(load_from_path(&path), AppSettings::default());
        assert_eq!(
            fs::read_to_string(&path).expect("re-read corrupt file"),
            corrupt
        );

        // Atomic save creates file and overwrites existing file cleanly, leaving no .tmp behind
        let first = AppSettings {
            theme: ThemeSetting::Light,
            density: DensitySetting::Comfortable,
            reduce_motion: true,
            refresh_interval_ms: Some(2_000),
            start_paused: true,
            ancestor_depth: 7,
            show_exited_children: false,
            hide_sensitive_values: true,
            ..AppSettings::default()
        };
        assert_eq!(save_to_path(&path, &first).expect("first save"), first);
        assert_eq!(load_from_path(&path), first);

        let second = AppSettings {
            theme: ThemeSetting::System,
            refresh_interval_ms: None,
            ancestor_depth: 10,
            ..first.clone()
        };
        assert_eq!(
            save_to_path(&path, &second).expect("overwrite save"),
            second
        );
        assert_eq!(load_from_path(&path), second);

        let leftover_tmps: Vec<_> = fs::read_dir(&dir)
            .expect("read test dir")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(
            leftover_tmps.is_empty(),
            "leftover tmp files: {leftover_tmps:?}"
        );

        // Invalid save returns Err without touching disk
        let bad = AppSettings {
            refresh_interval_ms: Some(50),
            ..second.clone()
        };
        assert!(save_to_path(&path, &bad).is_err());
        assert_eq!(load_from_path(&path), second);

        // Reset deletes file and returns defaults
        assert_eq!(reset_at_path(&path).expect("reset"), AppSettings::default());
        assert!(!path.exists());
        // Reset when already missing is idempotent
        assert_eq!(
            reset_at_path(&path).expect("second reset"),
            AppSettings::default()
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
