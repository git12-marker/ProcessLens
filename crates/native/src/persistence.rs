//! Atomic settings persistence backed by `settings.json`.

use std::fs::{self, File};
#[cfg(test)]
use std::io::ErrorKind;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use processlens_core::{
    AppSettings, DensitySetting, GraphLayoutMode, GraphViewMode, MAX_ANCESTOR_DEPTH,
    MAX_INSPECTOR_WIDTH_PX, MAX_REFRESH_INTERVAL_MS, MIN_ANCESTOR_DEPTH, MIN_INSPECTOR_WIDTH_PX,
    MIN_REFRESH_INTERVAL_MS, ThemeSetting,
};
use serde_json::Value;

/// Canonical settings filename shared with ProcessLens v0.1.2.
pub const SETTINGS_FILE_NAME: &str = "settings.json";

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Parses `raw` JSON into [`AppSettings`], recovering each field independently.
///
/// Corrupt or non-object root JSON falls back to [`AppSettings::default`].
/// Individual missing, mistyped, unknown-enum, or out-of-range fields fall back
/// to their defaults without discarding valid sibling fields.
pub fn recover_settings_from_json(raw: &str) -> AppSettings {
    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(raw) else {
        return AppSettings::default();
    };

    let mut out = AppSettings::default();

    if let Some(v) = obj.get("theme")
        && let Ok(theme) = serde_json::from_value::<ThemeSetting>(v.clone())
    {
        out.theme = theme;
    }
    if let Some(v) = obj.get("density")
        && let Ok(density) = serde_json::from_value::<DensitySetting>(v.clone())
    {
        out.density = density;
    }
    if let Some(b) = obj.get("reduceMotion").and_then(Value::as_bool) {
        out.reduce_motion = b;
    }
    if let Some(v) = obj.get("refreshIntervalMs") {
        if v.is_null() {
            out.refresh_interval_ms = None;
        } else if let Ok(ms) = serde_json::from_value::<u32>(v.clone())
            && (MIN_REFRESH_INTERVAL_MS..=MAX_REFRESH_INTERVAL_MS).contains(&ms)
        {
            out.refresh_interval_ms = Some(ms);
        }
    }
    if let Some(b) = obj.get("startPaused").and_then(Value::as_bool) {
        out.start_paused = b;
    }
    if let Some(v) = obj.get("ancestorDepth")
        && let Ok(depth) = serde_json::from_value::<usize>(v.clone())
        && (MIN_ANCESTOR_DEPTH..=MAX_ANCESTOR_DEPTH).contains(&depth)
    {
        out.ancestor_depth = depth;
    }
    if let Some(b) = obj.get("showExitedChildren").and_then(Value::as_bool) {
        out.show_exited_children = b;
    }
    if let Some(b) = obj.get("hideSensitiveValues").and_then(Value::as_bool) {
        out.hide_sensitive_values = b;
    }
    if let Some(Value::Object(gobj)) = obj.get("graph") {
        if let Some(v) = gobj.get("layoutMode")
            && let Ok(mode) = serde_json::from_value::<GraphLayoutMode>(v.clone())
        {
            out.graph.layout_mode = mode;
        }
        if let Some(v) = gobj.get("viewMode")
            && let Ok(view) = serde_json::from_value::<GraphViewMode>(v.clone())
        {
            out.graph.view_mode = view;
        }
        if let Some(b) = gobj.get("showMinimap").and_then(Value::as_bool) {
            out.graph.show_minimap = b;
        }
        if let Some(b) = gobj.get("inspectorOpen").and_then(Value::as_bool) {
            out.graph.inspector_open = b;
        }
        if let Some(v) = gobj.get("inspectorWidthPx")
            && let Ok(width) = serde_json::from_value::<u16>(v.clone())
            && (MIN_INSPECTOR_WIDTH_PX..=MAX_INSPECTOR_WIDTH_PX).contains(&width)
        {
            out.graph.inspector_width_px = width;
        }
        if let Some(b) = gobj.get("hintDismissed").and_then(Value::as_bool) {
            out.graph.hint_dismissed = b;
        }
    }

    debug_assert!(out.validate().is_ok());
    out
}

/// Loads settings from `path` with per-field recovery, without modifying disk.
///
/// Missing, unreadable, or corrupt files return [`AppSettings::default`].
/// Individual invalid fields fall back to defaults while preserving valid
/// sibling fields, leaving the file untouched on disk.
pub fn load_from_path(path: &Path) -> AppSettings {
    let Ok(raw) = fs::read_to_string(path) else {
        return AppSettings::default();
    };
    recover_settings_from_json(&raw)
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

    #[test]
    fn persistence_graph_preferences_migration_and_bounds() {
        let dir = unique_test_dir("graph_migration");
        let path = dir.join(SETTINGS_FILE_NAME);

        // Full beta.3 JSON with custom graph object round-trips cleanly.
        let beta3 = r#"{
  "theme": "light",
  "density": "comfortable",
  "reduceMotion": true,
  "refreshIntervalMs": 2000,
  "startPaused": false,
  "ancestorDepth": 6,
  "showExitedChildren": false,
  "hideSensitiveValues": true,
  "graph": {
    "layoutMode": "crescent",
    "viewMode": "outline",
    "showMinimap": false,
    "inspectorOpen": false,
    "inspectorWidthPx": 460,
    "hintDismissed": true
  }
}"#;
        fs::write(&path, beta3).expect("write beta3 json");
        let loaded = load_from_path(&path);
        assert_eq!(loaded.theme, ThemeSetting::Light);
        assert_eq!(
            loaded.graph.layout_mode,
            processlens_core::GraphLayoutMode::Crescent
        );
        assert_eq!(
            loaded.graph.view_mode,
            processlens_core::GraphViewMode::Outline
        );
        assert!(!loaded.graph.show_minimap);
        assert!(!loaded.graph.inspector_open);
        assert_eq!(loaded.graph.inspector_width_px, 460);
        assert!(loaded.graph.hint_dismissed);

        // Partial graph object defaults remaining graph fields.
        fs::write(&path, r#"{"graph":{"layoutMode":"crescent"}}"#).expect("write partial graph");
        let partial = load_from_path(&path);
        assert_eq!(
            partial.graph.layout_mode,
            processlens_core::GraphLayoutMode::Crescent
        );
        assert_eq!(
            partial.graph.view_mode,
            processlens_core::GraphViewMode::Canvas
        );
        assert!(partial.graph.show_minimap);
        assert_eq!(
            partial.graph.inspector_width_px,
            processlens_core::DEFAULT_INSPECTOR_WIDTH_PX
        );

        // Out-of-range graph.inspectorWidthPx defaults only that field, preserving valid siblings
        // and leaving the file untouched on disk.
        for bad_width in [200_u16, 999_u16] {
            let bad = format!(
                r#"{{"theme":"light","graph":{{"layoutMode":"crescent","viewMode":"outline","inspectorOpen":false,"inspectorWidthPx":{bad_width}}}}}"#
            );
            fs::write(&path, &bad).expect("write bad graph width");
            let recovered = load_from_path(&path);
            assert!(recovered.validate().is_ok());
            assert_eq!(recovered.theme, ThemeSetting::Light);
            assert_eq!(recovered.graph.layout_mode, GraphLayoutMode::Crescent);
            assert_eq!(recovered.graph.view_mode, GraphViewMode::Outline);
            assert!(!recovered.graph.inspector_open);
            assert_eq!(
                recovered.graph.inspector_width_px,
                processlens_core::DEFAULT_INSPECTOR_WIDTH_PX
            );
            assert_eq!(fs::read_to_string(&path).expect("re-read"), bad);

            // Strict validation on save still rejects invalid inspector widths without touching disk.
            let mut invalid_save = recovered;
            invalid_save.graph.inspector_width_px = bad_width;
            assert!(save_to_path(&path, &invalid_save).is_err());
            assert_eq!(fs::read_to_string(&path).expect("re-read after err"), bad);
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn persistence_per_field_recovery_preserves_valid_siblings() {
        let dir = unique_test_dir("per_field_recovery");
        let path = dir.join(SETTINGS_FILE_NAME);

        // 1. Out-of-range refreshIntervalMs & ancestorDepth preserve valid siblings.
        for (bad_interval, bad_depth) in [(100_u32, 1_usize), (999_999_u32, 99_usize)] {
            let raw = format!(
                r#"{{"theme":"light","density":"comfortable","hideSensitiveValues":true,"refreshIntervalMs":{bad_interval},"ancestorDepth":{bad_depth}}}"#
            );
            fs::write(&path, &raw).expect("write out-of-range json");
            let loaded = load_from_path(&path);
            assert!(loaded.validate().is_ok());
            assert_eq!(loaded.theme, ThemeSetting::Light);
            assert_eq!(loaded.density, DensitySetting::Comfortable);
            assert!(loaded.hide_sensitive_values);
            assert_eq!(loaded.refresh_interval_ms, Some(1_000));
            assert_eq!(loaded.ancestor_depth, 5);
            assert_eq!(fs::read_to_string(&path).expect("disk untouched"), raw);
        }

        // 2. Invalid/future enum names and wrong JSON types preserve valid sibling fields.
        let mixed = r#"{
            "theme": "futureTheme",
            "density": "comfortable",
            "reduceMotion": "yes",
            "refreshIntervalMs": "fast",
            "startPaused": true,
            "ancestorDepth": -3,
            "showExitedChildren": false,
            "hideSensitiveValues": true,
            "graph": {
                "layoutMode": "futureArc",
                "viewMode": "outline",
                "showMinimap": "nope",
                "inspectorOpen": false,
                "inspectorWidthPx": 440,
                "hintDismissed": true
            }
        }"#;
        fs::write(&path, mixed).expect("write mixed invalid json");
        let recovered = load_from_path(&path);
        assert!(recovered.validate().is_ok());
        assert_eq!(recovered.theme, ThemeSetting::Dark);
        assert_eq!(recovered.density, DensitySetting::Comfortable);
        assert!(!recovered.reduce_motion);
        assert_eq!(recovered.refresh_interval_ms, Some(1_000));
        assert!(recovered.start_paused);
        assert_eq!(recovered.ancestor_depth, 5);
        assert!(!recovered.show_exited_children);
        assert!(recovered.hide_sensitive_values);
        assert_eq!(recovered.graph.layout_mode, GraphLayoutMode::Standard);
        assert_eq!(recovered.graph.view_mode, GraphViewMode::Outline);
        assert!(recovered.graph.show_minimap);
        assert!(!recovered.graph.inspector_open);
        assert_eq!(recovered.graph.inspector_width_px, 440);
        assert!(recovered.graph.hint_dismissed);
        assert_eq!(fs::read_to_string(&path).expect("disk untouched"), mixed);

        // 3. Explicit null refreshIntervalMs stays None (paused) even when another field is invalid.
        let paused_with_bad_depth =
            r#"{"refreshIntervalMs":null,"ancestorDepth":99,"theme":"light"}"#;
        fs::write(&path, paused_with_bad_depth).expect("write paused json");
        let paused = load_from_path(&path);
        assert!(paused.validate().is_ok());
        assert_eq!(paused.refresh_interval_ms, None);
        assert_eq!(paused.ancestor_depth, 5);
        assert_eq!(paused.theme, ThemeSetting::Light);

        // 4. Non-object graph resets only graph while preserving valid top-level fields.
        let bad_graph = r#"{"theme":"system","density":"comfortable","graph":"broken"}"#;
        fs::write(&path, bad_graph).expect("write non-object graph");
        let recovered_bg = load_from_path(&path);
        assert!(recovered_bg.validate().is_ok());
        assert_eq!(recovered_bg.theme, ThemeSetting::System);
        assert_eq!(recovered_bg.density, DensitySetting::Comfortable);
        assert_eq!(
            recovered_bg.graph,
            processlens_core::GraphPreferences::default()
        );

        // 5. Non-object root JSON and corrupt JSON fall back cleanly without touching disk.
        for bad_root in ["[]", r#""str""#, "123", "{not json"] {
            fs::write(&path, bad_root).expect("write bad root");
            let loaded = load_from_path(&path);
            assert!(loaded.validate().is_ok());
            assert_eq!(loaded, AppSettings::default());
            assert_eq!(fs::read_to_string(&path).expect("disk untouched"), bad_root);
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
