//! JobFinder app shell (Phase 0 skeleton).
//!
//! Grows into the full command/event surface in Phase 8 (plan.md §2.4):
//! commands, menus, tray, close guard and the CLI/headless entry. Phase 0
//! only proves the pipeline end to end: one window, one command, plugins
//! wired, single-instance focus-on-second-launch.

use jf_platform::constants;
use serde::Serialize;
use tauri::Manager;

/// Basic app information for the UI header / diagnostics.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub identifier: String,
    pub os: String,
    /// `Some` when `JOBFINDER_HOME` overrides the data folder.
    pub data_dir_override: Option<String>,
}

/// Name, version, bundle id, OS and the `JOBFINDER_HOME` override (if any) —
/// shown by the UI placeholder header and handy for diagnostics.
#[tauri::command]
fn app_info(app: tauri::AppHandle) -> AppInfo {
    AppInfo {
        name: constants::PRODUCT_NAME.to_string(),
        version: app.package_info().version.to_string(),
        identifier: constants::BUNDLE_ID.to_string(),
        os: std::env::consts::OS.to_string(),
        data_dir_override: std::env::var(constants::DATA_DIR_ENV)
            .ok()
            .filter(|value| !value.is_empty()),
    }
}

/// Build and run the Tauri application.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Second launch: focus (and unminimise) the existing window instead
        // of starting a copy. The callback also receives the forwarded CLI
        // args, which Phase 8 uses for `--scheduled` (plan D12, spike S6).
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![app_info])
        .run(tauri::generate_context!())
        .unwrap_or_else(|error| {
            eprintln!("error while running JobFinder: {error}");
            std::process::exit(1);
        });
}
