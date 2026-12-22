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
    ctrl.channel = Some(channel);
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
pub fn trigger_manual_sample(state: State<'_, AppState>) -> Result<MonitoringDto, ApiError> {
    {
        let (lock, cvar) = &*state.control;
        let mut ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
        ctrl.manual_requested = true;
        cvar.notify_all();
    }
    Ok(state.monitoring_dto())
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

    let mut svc = state
        .roadmap_service
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    svc.build_or_get(
        state.inspector.as_ref(),
        &records,
        &key,
        options,
        mode,
        observed_at_ms,
        monitoring_started_at_ms,
        refresh,
    )
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> SettingsDto {
    state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

#[tauri::command]
pub fn save_settings(
    state: State<'_, AppState>,
    settings: SettingsDto,
) -> Result<SettingsDto, ApiError> {
    let saved = settings::save_to_path(&state.settings_path, &settings)?;
    {
        let mut current = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        *current = saved.clone();
    }
    {
        let (lock, cvar) = &*state.control;
        let mut ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
        ctrl.interval_ms = saved.refresh_interval_ms;
        if saved.refresh_interval_ms.is_none() {
            ctrl.paused = true;
        }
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
