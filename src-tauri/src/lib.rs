//! JobFinder app shell — the thin Mac slice (plan M3, D30).
//!
//! Startup: data folder → database → interrupted-run fix-up. Commands:
//! see `generate_handler!` below (plan 8.2 list). Events:
//! `scan://progress`, `scan://finished`, `ui://close-blocked`.
//!
//! Close guard (D3, D18): while this process scans, closing the window and
//! quitting (⌘Q, menu) are refused and the UI is told via
//! `ui://close-blocked`; the scan finishes and saves. When idle, closing
//! quits. Menus, tray, CLI and the scheduled path come in P8.

pub mod api_cv;
pub mod api_portals;
pub mod api_runs;
pub mod api_settings;
pub mod cli;
pub mod commands;
pub mod logging;
pub mod runner;
pub mod schedule;
pub mod state;

use state::AppState;
use tauri::{Emitter, Manager, RunEvent, WindowEvent};

/// Event: a close or quit was refused because a scan is running.
pub const EV_CLOSE_BLOCKED: &str = "ui://close-blocked";

/// Whether this app is scanning (false before the state exists).
fn scanning(app: &tauri::AppHandle) -> bool {
    app.try_state::<AppState>().is_some_and(|s| s.is_scanning())
}

/// Entry point: the command line decides between the window and a CLI mode
/// (spec §12).
pub fn run() {
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let mode = match cli::parse(&args) {
        Ok(m) => m,
        Err((msg, code)) => {
            if code == 0 {
                print!("{msg}");
            } else {
                eprint!("{msg}");
            }
            std::process::exit(code);
        }
    };
    if mode == cli::Mode::Gui {
        return run_gui();
    }
    let dir = match jf_platform::data_dir::resolve() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("DATA_DIR_ERROR: {e}");
            std::process::exit(1);
        }
    };
    let code = match mode {
        cli::Mode::Scan { open, scheduled } => cli::run_scan(&dir, open, scheduled),
        cli::Mode::Settings { get, set } => cli::run_settings(&dir, &get, &set),
        cli::Mode::Gui => 0,
    };
    std::process::exit(code);
}

/// Startup (plan 8.1): data folder → database → interrupted-run fix-up
/// (in `AppState::open`) → schedule self-repair. Window geometry comes with
/// 8.3 (D13).
fn startup() -> anyhow::Result<AppState> {
    let dir = jf_platform::data_dir::resolve()?;
    let state = AppState::open(&dir)?;
    state.log.app(&format!("started v{}", env!("CARGO_PKG_VERSION")));
    if let Some(t) = schedule::target() {
        match jf_platform::scheduler::repair(&t) {
            Ok(true) => state.log.app("daily schedule re-registered for this app location"),
            Ok(false) => {}
            Err(e) => state.log.app(&format!("schedule repair failed: {}", e.code())),
        }
    }
    Ok(state)
}

/// Build and run the window.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
fn run_gui() {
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
            app.manage(startup()?);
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
            api_settings::get_settings,
            api_settings::save_settings,
            api_settings::parse_queries,
            api_settings::set_ui_lang,
            api_cv::cv_get,
            api_cv::cv_upload_path,
            api_cv::cv_upload_bytes,
            api_cv::cv_apply,
            api_cv::cv_restore,
            api_portals::portals_list,
            api_portals::portal_test,
            api_portals::portal_add,
            api_portals::portal_toggle,
            api_portals::portal_delete,
            api_runs::get_summary,
            api_runs::get_history,
            api_runs::rescore_start,
            api_runs::schedule_get,
            api_runs::schedule_set,
            api_runs::export_view,
            api_runs::reset_all,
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
