//! Spike S6 — single instance + `--scheduled` args forwarding.
//!
//! Start instance A (the GUI). Start instance B with `--scheduled x`:
//! B must hand its args to A and exit; A's callback receives
//! `(args, cwd)` and logs them to `args.log` next to this crate. Phase 8
//! uses exactly this to trigger a scan from the OS scheduler without a
//! second window (plan D12).

use std::io::Write;
use tauri::Manager;

fn main() {
    let log_path = concat!(env!("CARGO_MANIFEST_DIR"), "/args.log");

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(move |app, args, cwd| {
            println!("[s6] second-instance callback: args={args:?} cwd={cwd}");
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(log_path)
                .expect("open args.log");
            writeln!(file, "args={args:?} cwd={cwd}").expect("write args.log");

            // Focus the existing window (what the real app does too).
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .build(tauri::generate_context!())
        .expect("build spike app");

    // Remove the log from a previous run so the test is unambiguous.
    let _ = std::fs::remove_file(log_path);

    app.run(|_handle, _exit_reason| {});
}
