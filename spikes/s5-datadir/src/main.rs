//! Spike S5 — webview data directory.
//!
//! Question: can the webview's data (localStorage/cache/WebView2 profile) be
//! pinned under our own data folder, and cleared or deleted during *full
//! reset* while the app runs?
//!
//! Findings (from tauri-utils config docs + runtime API, confirmed here by
//! compiling the calls):
//!
//! - Config `app.windows[].dataDirectory` is **relative to appDataDir()/label**;
//!   absolute paths need `WebviewWindowBuilder::data_directory()` at runtime —
//!   that is what jf-platform will use (data folder / "webview").
//! - **macOS/iOS: `dataDirectory` unsupported in WKWebView**; the documented
//!   replacement is `dataStoreIdentifier` (macOS 14+). WebKit data already
//!   lands under appDataDir, so on macOS reset clears via
//!   `clear_all_browsing_data()` instead of deleting files.
//! - Windows WebView2 locks its profile files while running → deletion must be
//!   deferred: clear via API now, delete on next start using a marker file.
//!
//! This spike opens one window with `data_directory` set to a scratch folder,
//! prints the resolved path, clears all browsing data, and exits.

use tauri::{WebviewWindowBuilder, WebviewWindow};

fn main() {
    let data_dir = std::env::temp_dir().join("jf-s5-webview");
    std::fs::create_dir_all(&data_dir).unwrap();

    let app = tauri::Builder::default()
        .setup(move |app| {
            let window: WebviewWindow = WebviewWindowBuilder::new(app, "custom", tauri::WebviewUrl::App("index.html".into()))
                .data_directory(data_dir.clone())
                .build()?;
            println!("[s5] window built with data_directory={}", data_dir.display());

            // Reset path 1: clear via API while the app runs.
            match window.clear_all_browsing_data() {
                Ok(()) => println!("[s5] clear_all_browsing_data() OK"),
                Err(e) => println!("[s5] clear_all_browsing_data() FAILED: {e}"),
            }

            // What actually landed in the folder?
            let mut entries: Vec<String> = std::fs::read_dir(&data_dir)
                .unwrap()
                .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
                .collect();
            entries.sort();
            println!("[s5] data dir contents: {entries:?}");

            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(600));
                handle.exit(0);
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("build spike app");

    app.run(|_handle, _exit_reason| {
        // Reset path 2 (deferred deletion) can only be verified on a second
        // start: WebView2 holds locks while running, so reset writes a marker
        // and the next start deletes the folder first.
        println!("[s5] exiting; deferred deletion would run on next start");
    });
}
