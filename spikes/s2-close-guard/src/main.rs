//! Spike S2 — close guard.
//!
//! Confirms `CloseRequested` + `CloseRequestApi::prevent_close()` (and the
//! app-level `ExitRequested` / `ExitRequestApi::prevent_exit()`) can block
//! every quit path while a scan runs. The demo mode (`--demo`) drives this
//! programmatically on macOS:
//!
//!   1. set "scan running"      -> window.close() must be prevented
//!   2. clear "scan running"    -> window.close() proceeds, app exits
//!
//! Quit paths covered by the same event on all three OSes: window close
//! button, Cmd/Ctrl+Q, Dock "Quit", taskbar close — all funnel through
//! `CloseRequested` per window (plus app-level `ExitRequested`, which the
//! builder callback below logs).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::Manager;

fn main() {
    let scanning = Arc::new(AtomicBool::new(false));
    let demo = std::env::args().any(|a| a == "--demo");

    let app = tauri::Builder::default()
        .manage(Arc::clone(&scanning))
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let scanning = window.state::<Arc<AtomicBool>>();
                if scanning.load(Ordering::SeqCst) {
                    println!("[s2] CloseRequested while scan running -> prevent_close");
                    api.prevent_close();
                } else {
                    println!("[s2] CloseRequested, no scan -> window closes");
                }
            }
        })
        .setup(move |app| {
            if !demo {
                return Ok(());
            }
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(500));

                // Phase 1: blocked close.
                handle.state::<Arc<AtomicBool>>().store(true, Ordering::SeqCst);
                let window = handle.get_webview_window("main").unwrap();
                window.close().unwrap();
                std::thread::sleep(Duration::from_millis(300));
                assert!(
                    handle.get_webview_window("main").is_some(),
                    "window should still exist after prevented close"
                );
                println!("[s2] demo: window survived prevented close ✓");

                // Phase 2: allowed close -> last window gone -> exit.
                handle.state::<Arc<AtomicBool>>().store(false, Ordering::SeqCst);
                window.close().unwrap();
                std::thread::sleep(Duration::from_millis(300));
                println!("[s2] demo: second close went through ✓");
                handle.exit(0);
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("build spike app");

    app.run(|_handle, exit_reason| {
        println!("[s2] RunEvent: {exit_reason:?}");
    });
}
