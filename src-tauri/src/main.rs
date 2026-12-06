// Prevents an additional console window on Windows in release builds.
// CLI mode (`--get`/`--set`/`scan`) attaches to the parent console in Phase 8.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    jobfinder_lib::run()
}
