fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&[
        "get_snapshot",
        "subscribe_ticks",
        "set_refresh_interval",
        "trigger_manual_sample",
        "get_process_detail",
        "verify_signature",
        "get_roadmap",
        "get_settings",
        "save_settings",
        "reset_settings",
    ]);
    let attributes = tauri_build::Attributes::new().app_manifest(manifest);
    tauri_build::try_build(attributes).expect("failed to build ProcessLens Tauri manifest");
}
