//! App actions shared by commands, menus, tray and single-instance
//! (plan 8.3): notifications, the one quit path with the close guard,
//! opening targets, menu/tray events, language switch, window geometry.

use crate::commands::{CmdError, start_scan};
use crate::menu::{build_menu, build_tray_menu};
use crate::state::AppState;
use crate::window_state::{self, Geometry};
use jf_platform::open::{Openable, ensure_config, resolve};
use std::path::Path;
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager};

/// Event: a close or quit was refused because a scan is running.
pub const EV_CLOSE_BLOCKED: &str = "ui://close-blocked";
/// Event: a menu item the window handles (payload: the item id).
pub const EV_MENU_ACTION: &str = "ui://menu-action";
/// Event: the interface language changed (payload: `en` / `lt` / `ru`).
pub const EV_LANG: &str = "ui://lang";
/// Event: an action outside a command failed (payload: [`CmdError`]).
pub const EV_ERROR: &str = "ui://error";
/// Id of the tray icon.
pub const TRAY_ID: &str = "main";

/// Menu ids the window handles itself.
const UI_ACTIONS: &[&str] = &[
    "settings",
    "add_portal",
    "daily_scan",
    "view_results",
    "view_history",
    "view_scans",
    "view_sources",
    "view_settings",
    "view_profile",
    "refresh",
];

/// Whether forwarded / command-line arguments ask for the scheduled scan.
pub fn is_scheduled(args: &[String]) -> bool {
    args.iter().any(|a| a == "scan") && args.iter().any(|a| a == "--scheduled")
}

/// Show a system notification titled "JobFinder" (best effort).
pub fn notify(app: &AppHandle, text: &str) {
    use tauri_plugin_notification::NotificationExt;
    let _ = app.notification().builder().title("JobFinder").body(text).show();
}

/// Whether this process is scanning.
pub fn scanning(app: &AppHandle) -> bool {
    app.try_state::<AppState>().is_some_and(|s| s.is_scanning())
}

/// The one quit path (menu, tray): refused while scanning (D3), otherwise
/// save the window geometry and exit.
pub fn request_quit(app: &AppHandle) {
    if scanning(app) {
        let _ = app.emit(EV_CLOSE_BLOCKED, ());
        show_window(app);
        return;
    }
    save_geometry(app);
    app.exit(0);
}

/// Show, unminimise and focus the main window.
pub fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Open a checked target (see `jf_platform::open`).
pub fn open_kind(app: &AppHandle, data_dir: &Path, kind: &str, url: Option<&str>) -> Result<(), CmdError> {
    use tauri_plugin_opener::OpenerExt;
    if kind == "config" {
        ensure_config(data_dir).map_err(|e| CmdError::new("OPEN_FAILED", e))?;
    }
    let opened = match resolve(kind, url, data_dir).map_err(|e| CmdError::new(e.code(), e))? {
        Openable::Url(u) => app.opener().open_url(u, None::<&str>),
        Openable::Path(p) => app.opener().open_path(p.to_string_lossy(), None::<&str>),
    };
    opened.map_err(|e| CmdError::new("OPEN_FAILED", e))
}

/// The interface language from the settings.
pub fn ui_lang(data_dir: &Path) -> &'static str {
    jf_core::overrides::Overrides::load(&data_dir.join(jf_platform::constants::CONFIG_FILE))
        .and_then(|o| o.config())
        .map(|c| jf_engine::report::lang_code(&c))
        .unwrap_or("en")
}

/// The saved interface scale (1.0 if the config can't be read).
pub fn ui_scale(data_dir: &Path) -> f64 {
    jf_core::overrides::Overrides::load(&data_dir.join(jf_platform::constants::CONFIG_FILE))
        .and_then(|o| o.config())
        .map(|c| c.ui_scale)
        .unwrap_or(1.0)
}

/// Zoom the main window's page to `scale` (text, tables, controls all follow).
pub fn apply_scale(app: &AppHandle, scale: f64) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_zoom(scale);
    }
}

/// Save and apply a new interface scale; out-of-range values are refused
/// (`OUT_OF_RANGE`) and nothing changes.
pub fn set_scale(app: &AppHandle, scale: f64) -> Result<(), CmdError> {
    let state = app.state::<AppState>();
    crate::api_settings::save_patch(
        &state.data_dir.join(jf_platform::constants::CONFIG_FILE),
        &serde_json::json!({ "ui_scale": scale }),
    )?;
    apply_scale(app, scale);
    Ok(())
}

/// Build (or rebuild) the app and tray menus in `lang`.
pub fn install_menus(app: &AppHandle, lang: &str) -> tauri::Result<()> {
    app.set_menu(build_menu(app, lang)?)?;
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        tray.set_menu(Some(build_tray_menu(app, lang)?))?;
    }
    Ok(())
}

/// Create the tray icon with its menu.
pub fn install_tray(app: &AppHandle, lang: &str) -> tauri::Result<()> {
    let mut tray = tauri::tray::TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("JobFinder")
        .menu(&build_tray_menu(app, lang)?)
        .on_menu_event(|app, e| on_menu(app, e.id().as_ref()));
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Switch the interface language: save it, rebuild the menus, tell the window.
pub fn switch_lang(app: &AppHandle, lang: &str) -> Result<(), CmdError> {
    let state = app.state::<AppState>();
    crate::api_settings::save_patch(
        &state.data_dir.join(jf_platform::constants::CONFIG_FILE),
        &serde_json::json!({ "ui_lang": lang }),
    )?;
    install_menus(app, lang).map_err(|e| CmdError::new("MENU_ERROR", e))?;
    let _ = app.emit(EV_LANG, lang);
    Ok(())
}

/// A menu or tray item was chosen.
pub fn on_menu(app: &AppHandle, id: &str) {
    let data_dir = app.state::<AppState>().data_dir.clone();
    let result = match id {
        "quit" => {
            request_quit(app);
            Ok(())
        }
        "show" => {
            show_window(app);
            Ok(())
        }
        "scan_now" => {
            show_window(app);
            start_scan(app, None)
        }
        "lang_en" | "lang_lt" | "lang_ru" => switch_lang(app, &id[5..]),
        "open_data_folder" => open_kind(app, &data_dir, "data_folder", None),
        "open_report" => open_kind(app, &data_dir, "report", None),
        "open_config" => open_kind(app, &data_dir, "config", None),
        "reload" => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.reload();
            }
            Ok(())
        }
        other if UI_ACTIONS.contains(&other) => {
            show_window(app);
            let _ = app.emit(EV_MENU_ACTION, other);
            Ok(())
        }
        _ => Ok(()),
    };
    if let Err(e) = result {
        let _ = app.emit(EV_ERROR, e);
    }
}

/// Save the main window's geometry to `window.json`.
pub fn save_geometry(app: &AppHandle) {
    let (Some(w), Some(state)) = (app.get_webview_window("main"), app.try_state::<AppState>()) else {
        return;
    };
    let Ok(scale) = w.scale_factor() else { return };
    let (Ok(pos), Ok(size)) = (w.outer_position(), w.inner_size()) else {
        return;
    };
    let (pos, size) = (pos.to_logical::<f64>(scale), size.to_logical::<f64>(scale));
    let maximized = w.is_maximized().unwrap_or(false);
    // A maximised window keeps its last normal geometry.
    if maximized && let Some(mut g) = window_state::load(&state.data_dir) {
        g.maximized = true;
        window_state::save(&state.data_dir, &g);
        return;
    }
    let g = Geometry {
        x: pos.x,
        y: pos.y,
        width: size.width,
        height: size.height,
        maximized,
    };
    window_state::save(&state.data_dir, &g);
}

/// Restore the saved geometry if it fits a monitor, then show the window.
pub fn restore_and_show(app: &AppHandle, data_dir: &Path) {
    let Some(w) = app.get_webview_window("main") else {
        return;
    };
    apply_scale(app, ui_scale(data_dir));
    if let Some(g) = window_state::load(data_dir) {
        let monitors: Vec<window_state::Area> = w
            .available_monitors()
            .unwrap_or_default()
            .iter()
            .map(|m| {
                let s = m.scale_factor();
                let p = m.position().to_logical::<f64>(s);
                let z = m.size().to_logical::<f64>(s);
                (p.x, p.y, z.width, z.height)
            })
            .collect();
        if window_state::restorable(&g, &monitors) {
            let (width, height) = window_state::clamped_size(&g);
            let _ = w.set_size(LogicalSize::new(width, height));
            let _ = w.set_position(LogicalPosition::new(g.x, g.y));
        }
        if g.maximized {
            let _ = w.maximize();
        }
    }
    let _ = w.show();
    let _ = w.set_focus();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheduled_args() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(is_scheduled(&a(&["/x/jobfinder", "scan", "--no-open", "--scheduled"])));
        assert!(!is_scheduled(&a(&["/x/jobfinder", "scan", "--no-open"])));
        assert!(!is_scheduled(&a(&["/x/jobfinder"])));
    }

    #[test]
    fn ui_actions_are_menu_ids() {
        let ids: Vec<&str> = crate::menu::menu_spec()
            .into_iter()
            .flat_map(|(_, e)| e)
            .filter_map(|e| match e {
                crate::menu::Entry::Item(id, ..) => Some(id),
                _ => None,
            })
            .collect();
        for a in UI_ACTIONS {
            assert!(ids.contains(a), "{a}");
        }
    }
}
