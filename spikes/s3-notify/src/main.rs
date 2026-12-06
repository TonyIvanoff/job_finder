//! Spike S3 — notifications from headless (CLI) mode.
//!
//! The scheduled scan runs without a window; notifications must still work.
//! `tauri-plugin-notification` needs a running app, so the headless path uses
//! `notify-rust` directly (it is also what the plugin falls back to on Linux).
//! Shows one notification and prints the backend result.

fn main() {
    let result = notify_rust::Notification::new()
        .summary("JobFinder (spike)")
        .body("Headless notification from CLI mode")
        .show();

    match result {
        Ok(_handle) => println!("[s3] shown via backend"),
        Err(e) => println!("[s3] FAILED: {e}"),
    }

    // Second one with an action button (reset dialog parity later).
    let result = notify_rust::Notification::new()
        .summary("JobFinder (spike)")
        .body("With action button")
        .action("open", "Open report")
        .show();
    match result {
        Ok(_handle) => println!("[s3] shown with action"),
        Err(e) => println!("[s3] action variant FAILED: {e}"),
    }
}
