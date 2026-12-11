//! JobFinder app (plan P8).
//!
//! Launch modes: no arguments → the window; `scan --scheduled` → the daily
//! run: handed to a running window via single-instance (D12), else a
//! headless scan in this process with the window hidden, then exit; other
//! CLI arguments → `cli`. Startup: data folder → database → interrupted-run
//! fix-up → schedule self-repair → menus, tray, window geometry.
//!
//! Close guard (D3, D18): while scanning, closing the window and every quit
//! path (menu, tray, ⌘Q, last window) are refused and the UI is told via
//! `ui://close-blocked`; the scan finishes and saves. When idle, closing
//! quits.

pub mod actions;
pub mod api_cv;
pub mod api_marks;
pub mod api_portals;
pub mod api_runs;
pub mod api_settings;
pub mod cli;
pub mod commands;
pub mod logging;
pub mod menu;
pub mod runner;
pub mod schedule;
#[cfg(test)]
mod security_tests;
pub mod state;
pub mod window_state;

use actions::{EV_CLOSE_BLOCKED, is_scheduled, scanning};
use state::AppState;
use std::sync::atomic::Ordering;
use tauri::{Emitter, Manager, RunEvent, WindowEvent};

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
    match mode {
        cli::Mode::Gui => return run_gui(false),
        cli::Mode::Scan { scheduled: true, .. } => return run_gui(true),
        _ => {}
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

/// Show the full window once: menus, tray, saved geometry (also when a
/// window launch is handed to a running scheduled scan).
fn ensure_ui(app: &tauri::AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    if state.ui_ready.swap(true, Ordering::SeqCst) {
        actions::show_window(app);
        return;
    }
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    let lang = actions::ui_lang(&state.data_dir);
    if let Err(e) = actions::install_menus(app, lang).and_then(|()| actions::install_tray(app, lang)) {
        state.log.app(&format!("menu/tray error: {e}"));
    }
    actions::restore_and_show(app, &state.data_dir);
}

/// The scheduled run without a window: scan, notify, exit (unless the user
/// opened the window meanwhile).
fn scheduled_scan(app: &tauri::AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    let handle = app.clone();
    let done = Box::new(move |code: i32| {
        let ui = handle
            .try_state::<AppState>()
            .is_some_and(|s| s.ui_ready.load(Ordering::SeqCst));
        if !ui {
            handle.exit(code);
        }
    });
    if let Err(e) = commands::start_scan(app, Some(done)) {
        if let Some(state) = app.try_state::<AppState>() {
            state.log.app(&format!("scheduled scan not started: {}", e.code));
        }
        app.exit(1);
    }
}

/// Build and run the app; `scheduled` = the daily run.
fn run_gui(scheduled: bool) {
    let app = tauri::Builder::default()
        // Second launch: a scheduled run starts a scan here (D12); anything
        // else shows and focuses this window.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if is_scheduled(&args) {
                if !scanning(app)
                    && let Err(e) = commands::start_scan(app, None)
                {
                    let _ = app.emit(actions::EV_ERROR, e);
                }
                if app
                    .try_state::<AppState>()
                    .is_some_and(|s| s.ui_ready.load(Ordering::SeqCst))
                {
                    actions::show_window(app);
                }
            } else {
                ensure_ui(app);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            app.manage(startup()?);
            if scheduled {
                scheduled_scan(app.handle());
            } else {
                ensure_ui(app.handle());
            }
            Ok(())
        })
        .on_menu_event(|app, e| actions::on_menu(app, e.id().as_ref()))
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if scanning(window.app_handle()) {
                    api.prevent_close();
                    let _ = window.emit(EV_CLOSE_BLOCKED, ());
                } else {
                    actions::save_geometry(window.app_handle());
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
            api_settings::set_ui_scale,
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
            api_marks::set_favourite,
            api_marks::set_status,
            api_marks::get_favourites,
            api_marks::get_archive,
            api_marks::clear_archive,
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
        // `code` is set for our own `exit` calls (idle quit, end of the
        // scheduled run); other exit requests wait for a running scan.
        if let RunEvent::ExitRequested { api, code, .. } = event
            && code.is_none()
            && scanning(app)
        {
            api.prevent_exit();
            let _ = app.emit(EV_CLOSE_BLOCKED, ());
        }
    });
}
