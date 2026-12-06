//! Spike S4 — Linux tray behaviour + fallback.
//!
//! This crate proves the tray API compiles and the tray builds on the dev
//! machine (macOS). The Linux matrix (GNOME / KDE / XFCE) cannot run here;
//! findings are recorded in the plan's Decision log:
//!
//! - GNOME: needs the *AppIndicator* support extension (libayatana-appindicator);
//!   without it the tray silently does not appear.
//! - KDE: native StatusItemNotifier support — works out of the box.
//! - XFCE: works when `xfce4-status-notifier-plugin` is present.
//! - Fallback: tray is optional; every tray action must also live in the
//!   window/menu (spec §11.5 rule), so a missing tray loses nothing.
//!
//! The spike builds a tray with Show/Quit menu items and a left-click show
//! handler, then exits by itself.

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::Manager;

fn main() {
    let app = tauri::Builder::default()
        .setup(|app| {
            let icon_path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../src-tauri/icons/32x32.png");
            let icon = tauri::image::Image::from_path(icon_path)?;

            let show = MenuItem::with_id(app, "show", "Show window", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;

            let _tray = TrayIconBuilder::new()
                .icon(icon)
                .menu(&menu)
                .tooltip("JobFinder (spike)")
                .on_menu_event(|app, event| {
                    println!("[s4] menu event: {}", event.id().as_ref());
                    if event.id().as_ref() == "quit" {
                        app.exit(0);
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        println!("[s4] tray left-click -> show window");
                        if let Some(w) = tray.app_handle().get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                })
                .build(app)?;

            println!("[s4] tray built OK on {}", std::env::consts::OS);

            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(800));
                handle.exit(0);
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("build spike app");

    app.run(|_handle, _exit_reason| {});
}
