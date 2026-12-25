# crates/app/src

## Overview
Tauri 2 desktop backend implementation (`processlens-app`). Owns application lifecycle, the single background sampler thread, the 10 IPC commands (read-only OS inspection plus local settings/sampling controls), DTO validation, the `RoadmapService` LRU cache, and atomic local `settings.json` persistence.

## Interface
- `[Cargo.toml:processlens-app]` Binary `processlens` with features `default = []` and `custom-protocol = ["tauri/custom-protocol"]`; depends on `processlens-core`, `processlens-windows`, `serde`, `serde_json`, and `tauri = 2.13`.
- `[main.rs:main]` Manages `AppState`, starts the sampler thread in `setup`, stops it on `tauri::RunEvent::Exit`, and registers all 10 invoke handlers. `[main.rs:resolve_settings_path]` resolves `<app_config_dir>/settings.json` (fallback `<temp_dir>/processlens/settings.json`).
- `[commands.rs]` 10 Tauri commands (read-only OS inspection plus local settings/sampling controls):
  - Sync: `get_snapshot`, `subscribe_ticks(channel: Channel<TickDiffDto>)`, `set_refresh_interval(interval_ms: Option<u32>)`, `get_settings`, `save_settings(settings)`, `reset_settings`.
  - Async (`spawn_blocking`): `trigger_manual_sample`, `get_process_detail(key)`, `verify_signature(key)`, `get_roadmap(key, options, refresh)`.
- `[dto.rs]` `SCHEMA_VERSION` (`1`), `MIN_REFRESH_INTERVAL_MS` (`500`), `MAX_REFRESH_INTERVAL_MS` (`60_000`), `MIN_ANCESTOR_DEPTH` (`3`), `MAX_ANCESTOR_DEPTH` (`10`), `ApiError`, `MonitoringDto`, `SnapshotDto`, `TickDiffDto`, `ThemeSetting`, `DensitySetting`, `SettingsDto` (defaults: `Dark`, `Compact`, `reduce_motion: false`, `refresh_interval_ms: Some(1_000)`, `start_paused: false`, `ancestor_depth: 5`, `show_exited_children: true`, `hide_sensitive_values: false`), `validate_refresh_interval`, `SettingsDto::validate`.
- `[roadmap_service.rs]` `ROADMAP_LRU_CAP` (`10`), `RoadmapService` (`Default`, `new`, `build_or_get`).
- `[settings.rs]` `SETTINGS_FILE_NAME` (`"settings.json"`), `load_from_path`, `save_to_path`, `reset_at_path`.
- `[state.rs]` `SharedState`, `ControlState`, `AppState` (`new`, `monitoring_dto`, `snapshot_dto`, `start_sampler`, `stop_sampler`, `#[cfg(test)] sample_now`).

## Invariants
- `[main.rs:#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]]` Release builds use the Windows GUI subsystem.
- `[commands.rs:verify_signature]` Accepts only `ProcessKey`; executable paths are never passed from the UI over IPC.
- `[commands.rs:capability_grants_only_app_read_only_commands]` Test enforces that `capabilities/default.json` grants exactly the 10 `allow-*` app commands and forbids `core:`, `fs:`, `shell:`, and `http:` permissions.
- `[commands.rs:save_settings]` Forces `ctrl.paused = true` when `saved.refresh_interval_ms` is `None`; leaves `ctrl.paused` unchanged when `Some(...)`.
- `[dto.rs:validate_refresh_interval]` Rejects non-null intervals outside `500..=60_000` with `"invalid_interval"`. `[dto.rs:SettingsDto::validate]` rejects `ancestor_depth` outside `3..=10` with `"invalid_ancestor_depth"`.
- `[roadmap_service.rs:RoadmapService]` Clamps cache capacity to `capacity.max(1)`; keys entries by `(focus_key, sanitized.ancestor_depth, sanitized.max_children)`; evicts oldest-first when `entries.len() > capacity`. On cache hit with `!refresh` and exited focus, returns the cached model with `mode = RoadmapMode::Historical`; uncached or refreshed missing focus returns `"focus_not_found"`.
- `[settings.rs:load_from_path]` Falls back to `SettingsDto::default()` on missing, unreadable, malformed, or invalid JSON. `[settings.rs:save_to_path]` writes `*.json.tmp` before removing the old file and renaming, cleaning up the temp file on rename failure.
- `[state.rs:AppState::new]` Runs one baseline `sample_processes()` starting at `seq = 1`. `[state.rs:AppState::start_sampler]` spawns at most one `"processlens-sampler"` thread.
- `[state.rs:sampler_loop]` Blocks indefinitely on `cvar.wait` while paused or `interval_ms.is_none()` (zero OS polling). Clears `ctrl.channel` on send error. Estimates `payload_bytes` without double serialization.
- `[state.rs:monitoring_dto]` Acquires `shared` before `control`, matching `state.rs:snapshot_dto` and `commands.rs:get_roadmap`.
- `[commands.rs:trigger_manual_sample]` Runs directly on `spawn_blocking` without pushing to `ctrl.channel`.

## Side Effects
- `[main.rs:main]` / `[state.rs:AppState::start_sampler]` Spawns and joins the `"processlens-sampler"` OS thread on app startup and `RunEvent::Exit`.
- `[state.rs:AppState::new]` / `[state.rs:sampler_loop]` Reads `settings.json`, constructs `WindowsInspector`, polls `sample_processes()`, mutates `SharedState`, and streams `TickDiffDto` over `tauri::ipc::Channel`.
- `[commands.rs]` Executes blocking OS inspection (`sample_processes`, `quick_detail`, `verify_signature`, `modules`, `network_endpoints`, `services`) on Tauri's blocking pool, mutates `RoadmapService` LRU cache, wakes sampler condvar, and persists or deletes `settings.json` via `settings.rs`.

## Verification
- Run: `cargo test -p processlens-app`
