use std::sync::Arc;

use processlens_core::{
    Field, ProcessKey, QuickDetail, RoadmapMode, RoadmapModel, RoadmapOptions, SignatureInfo,
    SystemInspector,
};
use tauri::State;
use tauri::ipc::Channel;

use crate::dto::{
    ApiError, MonitoringDto, SettingsDto, SnapshotDto, TickDiffDto, validate_refresh_interval,
};
use crate::settings;
use crate::state::AppState;

#[tauri::command]
pub fn get_snapshot(state: State<'_, AppState>) -> SnapshotDto {
    state.snapshot_dto()
}

#[tauri::command]
pub fn subscribe_ticks(
    state: State<'_, AppState>,
    channel: Channel<TickDiffDto>,
) -> Result<(), ApiError> {
    let (lock, cvar) = &*state.control;
    let mut ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
    ctrl.channel.replace(channel);
    cvar.notify_all();
    Ok(())
}

#[tauri::command]
pub fn set_refresh_interval(
    state: State<'_, AppState>,
    interval_ms: Option<u32>,
) -> Result<MonitoringDto, ApiError> {
    validate_refresh_interval(interval_ms)?;
    {
        let (lock, cvar) = &*state.control;
        let mut ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
        ctrl.interval_ms = interval_ms;
        ctrl.paused = interval_ms.is_none();
        cvar.notify_all();
    }
    Ok(state.monitoring_dto())
}

#[tauri::command]
pub async fn trigger_manual_sample(state: State<'_, AppState>) -> Result<SnapshotDto, ApiError> {
    let inspector = Arc::clone(&state.inspector);
    let shared = Arc::clone(&state.shared);
    let control = Arc::clone(&state.control);
    let capabilities = state.capabilities.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let sampled_at_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);

        match inspector.sample_processes() {
            Ok(next_rows) => {
                let mut st = shared.lock().unwrap_or_else(|e| e.into_inner());
                st.rows = Arc::new(next_rows);
                st.seq += 1;
                st.sampled_at_ms = sampled_at_ms;
                st.last_error = None;
                let monitoring = {
                    let (lock, _) = &*control;
                    let ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
                    MonitoringDto {
                        interval_ms: ctrl.interval_ms,
                        paused: ctrl.paused,
                        last_sampled_at_ms: Some(st.sampled_at_ms),
                    }
                };
                Ok(SnapshotDto {
                    schema_version: crate::dto::SCHEMA_VERSION,
                    seq: st.seq,
                    sampled_at_ms: st.sampled_at_ms,
                    monitoring_started_at_ms: st.monitoring_started_at_ms,
                    rows: (*st.rows).clone(),
                    capabilities,
                    monitoring,
                    last_error: None,
                })
            }
            Err(err_msg) => {
                let mut st = shared.lock().unwrap_or_else(|e| e.into_inner());
                st.last_error = Some(err_msg.clone());
                Err(ApiError::new("sample_failed", err_msg))
            }
        }
    })
    .await
    .map_err(|err| ApiError::new("sample_task_error", err.to_string()))?
}

#[tauri::command]
pub async fn get_process_detail(
    state: State<'_, AppState>,
    key: ProcessKey,
) -> Result<QuickDetail, ApiError> {
    let inspector = Arc::clone(&state.inspector);
    tauri::async_runtime::spawn_blocking(move || inspector.quick_detail(&key))
        .await
        .map_err(|err| ApiError::new("detail_task_error", err.to_string()))
}

#[tauri::command]
pub async fn verify_signature(
    state: State<'_, AppState>,
    key: ProcessKey,
) -> Result<Field<SignatureInfo>, ApiError> {
    // Path is resolved strictly inside Rust from ProcessKey; caller cannot supply a path.
    let inspector = Arc::clone(&state.inspector);
    tauri::async_runtime::spawn_blocking(move || inspector.verify_signature(&key))
        .await
        .map_err(|err| ApiError::new("signature_task_error", err.to_string()))
}

#[tauri::command]
pub async fn get_roadmap(
    state: State<'_, AppState>,
    key: ProcessKey,
    options: RoadmapOptions,
    refresh: bool,
) -> Result<RoadmapModel, ApiError> {
    let (records, observed_at_ms, monitoring_started_at_ms, paused) = {
        let shared = state.shared.lock().unwrap_or_else(|e| e.into_inner());
        let (lock, _) = &*state.control;
        let ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
        (
            Arc::clone(&shared.rows),
            shared.sampled_at_ms,
            shared.monitoring_started_at_ms,
            ctrl.paused || ctrl.interval_ms.is_none(),
        )
    };
    let mode = if paused {
        RoadmapMode::Paused
    } else {
        RoadmapMode::Live
    };

    let inspector = Arc::clone(&state.inspector);
    let roadmap_service = Arc::clone(&state.roadmap_service);
    tauri::async_runtime::spawn_blocking(move || {
        let mut svc = roadmap_service.lock().unwrap_or_else(|e| e.into_inner());
        svc.build_or_get(
            inspector.as_ref(),
            &records,
            &key,
            options,
            mode,
            observed_at_ms,
            monitoring_started_at_ms,
            refresh,
        )
    })
    .await
    .map_err(|err| ApiError::new("roadmap_task_error", err.to_string()))?
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> SettingsDto {
    state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

pub(crate) fn apply_saved_interval(
    ctrl: &mut crate::state::ControlState,
    prev_interval_ms: Option<u32>,
    next_interval_ms: Option<u32>,
) {
    ctrl.interval_ms = next_interval_ms;
    if next_interval_ms.is_none() {
        ctrl.paused = true;
    } else if prev_interval_ms.is_none() {
        ctrl.paused = false;
    }
}

#[tauri::command]
pub fn save_settings(
    state: State<'_, AppState>,
    settings: SettingsDto,
) -> Result<SettingsDto, ApiError> {
    let saved = settings::save_to_path(&state.settings_path, &settings)?;
    let prev_interval_ms = {
        let mut current = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        let prev = current.refresh_interval_ms;
        *current = saved.clone();
        prev
    };
    {
        let (lock, cvar) = &*state.control;
        let mut ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
        apply_saved_interval(&mut ctrl, prev_interval_ms, saved.refresh_interval_ms);
        cvar.notify_all();
    }
    Ok(saved)
}

#[tauri::command]
pub fn reset_settings(state: State<'_, AppState>) -> Result<SettingsDto, ApiError> {
    let defaults = settings::reset_at_path(&state.settings_path)?;
    {
        let mut current = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        *current = defaults.clone();
    }
    {
        let (lock, cvar) = &*state.control;
        let mut ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
        ctrl.interval_ms = defaults.refresh_interval_ms;
        ctrl.paused = defaults.start_paused;
        cvar.notify_all();
    }
    Ok(defaults)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn capability_grants_only_app_read_only_commands() {
        let cap_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("capabilities")
            .join("default.json");
        let raw = std::fs::read_to_string(&cap_path).expect("read capabilities/default.json");
        let json: serde_json::Value = serde_json::from_str(&raw).expect("valid capability json");
        let perms: Vec<String> = json["permissions"]
            .as_array()
            .expect("permissions array")
            .iter()
            .map(|v| v.as_str().expect("string permission").to_string())
            .collect();

        let expected = [
            "allow-get-snapshot",
            "allow-subscribe-ticks",
            "allow-set-refresh-interval",
            "allow-trigger-manual-sample",
            "allow-get-process-detail",
            "allow-verify-signature",
            "allow-get-roadmap",
            "allow-get-settings",
            "allow-save-settings",
            "allow-reset-settings",
        ];

        assert_eq!(perms.len(), expected.len(), "unexpected extra permissions");
        for name in expected {
            assert!(
                perms.iter().any(|p| p == name),
                "missing required capability permission: {name}"
            );
        }
        for p in &perms {
            assert!(
                !p.starts_with("core:")
                    && !p.starts_with("fs:")
                    && !p.starts_with("shell:")
                    && !p.starts_with("http:"),
                "forbidden core/plugin permission found: {p}"
            );
        }
    }

    #[test]
    fn sample_now_bumps_sequence_and_returns_snapshot() {
        let tmp =
            std::env::temp_dir().join(format!("processlens_state_test_{}", std::process::id()));
        let state = AppState::new(tmp.join("settings.json"));
        let before = state.snapshot_dto();
        assert_eq!(before.seq, 1);

        let after = state.sample_now().expect("manual sample succeeds");
        assert_eq!(after.seq, 2);
        assert!(!after.rows.is_empty());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn apply_saved_interval_resumes_from_paused_and_preserves_manual_pause() {
        let mut ctrl = crate::state::ControlState {
            interval_ms: Some(1_000),
            paused: false,
            stop: false,
            channel: crate::state::ChannelSlot::default(),
        };

        // Saving interval = None pauses monitoring.
        apply_saved_interval(&mut ctrl, Some(1_000), None);
        assert_eq!(ctrl.interval_ms, None);
        assert!(ctrl.paused);

        // Switching from None back to Some(2000) resumes monitoring.
        apply_saved_interval(&mut ctrl, None, Some(2_000));
        assert_eq!(ctrl.interval_ms, Some(2_000));
        assert!(!ctrl.paused);

        // Manually pausing and saving an unrelated setting (same interval) preserves paused = true.
        ctrl.paused = true;
        apply_saved_interval(&mut ctrl, Some(2_000), Some(2_000));
        assert_eq!(ctrl.interval_ms, Some(2_000));
        assert!(ctrl.paused);
    }
}
