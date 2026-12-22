#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod dto;
mod roadmap_service;
mod settings;
mod state;

use std::path::PathBuf;

use tauri::Manager;

use crate::settings::SETTINGS_FILE_NAME;
use crate::state::AppState;

fn resolve_settings_path(app: &tauri::App) -> PathBuf {
    app.path()
        .app_config_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("processlens"))
        .join(SETTINGS_FILE_NAME)
}

fn main() {
    let app = tauri::Builder::default()
        .setup(|app| {
            let settings_path = resolve_settings_path(app);
            let app_state = AppState::new(settings_path);
            app_state.start_sampler();
            app.manage(app_state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::subscribe_ticks,
            commands::set_refresh_interval,
            commands::trigger_manual_sample,
            commands::get_process_detail,
            commands::verify_signature,
            commands::get_roadmap,
            commands::get_settings,
            commands::save_settings,
            commands::reset_settings,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build ProcessLens desktop application");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event
            && let Some(app_state) = app_handle.try_state::<AppState>()
        {
            app_state.stop_sampler();
        }
    });
}
