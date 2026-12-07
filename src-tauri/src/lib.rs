//! JobFinder app shell — the thin Mac slice (plan M3, D30).
//!
//! Startup: data folder → database → interrupted-run fix-up. Commands:
//! `app_info`, `get_scan_state`, `scan_start`, `get_results`, `open_target`. Events:
//! `scan://progress`, `scan://finished`, `ui://close-blocked`.
//!
//! Close guard (D3, D18): while this process scans, closing the window and
//! quitting (⌘Q, menu) are refused and the UI is told via
//! `ui://close-blocked`; the scan finishes and saves. When idle, closing
//! quits. Menus, tray, CLI and the scheduled path come in P8.

pub mod commands;
pub mod state;

use state::AppState;
use tauri::{Emitter, Manager, RunEvent, WindowEvent};

/// Event: a close or quit was refused because a scan is running.
pub const EV_CLOSE_BLOCKED: &str = "ui://close-blocked";

/// Whether this app is scanning (false before the state exists).
fn scanning(app: &tauri::AppHandle) -> bool {
    app.try_state::<AppState>().is_some_and(|s| s.is_scanning())
}

/// Build and run the Tauri application.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        // Second launch: focus (and unminimise) the existing window instead
        // of starting a copy. The forwarded args carry `--scheduled` in P8
        // (plan D12).
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let dir = jf_platform::data_dir::resolve()?;
            app.manage(AppState::open(&dir)?);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if scanning(window.app_handle()) {
                    api.prevent_close();
                    let _ = window.emit(EV_CLOSE_BLOCKED, ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::get_scan_state,
            commands::scan_start,
            commands::get_results,
            commands::open_target,
        ])
        .build(tauri::generate_context!());
    let app = match app {
        Ok(app) => app,
        Err(error) => {
            eprintln!("error while starting JobFinder: {error}");
            std::process::exit(1);
        }
    };
    app.run(|app, event| {
        if let RunEvent::ExitRequested { api, .. } = event {
            if scanning(app) {
                api.prevent_exit();
                let _ = app.emit(EV_CLOSE_BLOCKED, ());
            }
        }
    });
}
