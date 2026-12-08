//! Delete all data (spec §13, plan 7.4).
//!
//! Order: refuse while scanning → schedule → logging → database → web-view
//! data → every child of the data folder → in-memory state → recreate the
//! empty folder → verify. The app's live parts (database connection, log
//! files, schedule, memory) are reached through [`ResetHooks`], so the order
//! and the verification are tested here without a window.
//!
//! The data folder is emptied entirely, so every file the app writes there
//! is covered by construction; [`ARTIFACTS`] lists them for the confirmation
//! modal and the completeness test. Things stored *outside* the data folder
//! (web-view cache, the schedule) are listed by [`webview_dirs`] and the
//! scheduler, and verified too.

use crate::constants::{
    BUNDLE_ID, CONFIG_BACKUP_FILE, CONFIG_FILE, COOLDOWN_FILE, CV_DIR, CV_PROFILE_FILE, DB_FILE, REPORTS_DIR,
    SCAN_LOCK_FILE, SCAN_STATE_FILE,
};
use crate::data_dir::Os;
use std::path::{Path, PathBuf};

/// Logs folder inside the data folder (plan 8.1).
pub const LOGS_DIR: &str = "logs";
/// Saved window geometry (D13).
pub const WINDOW_FILE: &str = "window.json";
/// Web-view profile folder inside the data folder (plan Architecture).
pub const WEBVIEW_DIR: &str = "webview";

/// Every name the app writes in the data folder (temporary `*.tmp` files and
/// SQLite side files included by pattern in [`is_known_artifact`]).
pub const ARTIFACTS: &[&str] = &[
    CONFIG_FILE,
    CONFIG_BACKUP_FILE,
    DB_FILE,
    COOLDOWN_FILE,
    CV_PROFILE_FILE,
    CV_DIR,
    REPORTS_DIR,
    LOGS_DIR,
    SCAN_LOCK_FILE,
    SCAN_STATE_FILE,
    WINDOW_FILE,
    WEBVIEW_DIR,
];

/// Whether `name` (a child of the data folder) is something the app writes:
/// an [`ARTIFACTS`] entry, an SQLite side file (`jobs.db-wal`, `-shm`,
/// `-journal`) or a temporary file of one (`<name>.tmp`, `<stem>.json.tmp`).
pub fn is_known_artifact(name: &str) -> bool {
    let base = name.strip_suffix(".tmp").unwrap_or(name);
    let base = base
        .strip_suffix(".json")
        .map_or(base.to_string(), |s| format!("{s}.json"));
    ARTIFACTS.contains(&base.as_str())
        || ["-wal", "-shm", "-journal"]
            .iter()
            .any(|s| name == format!("{DB_FILE}{s}"))
}

/// Web-view data the OS keeps for the app outside the data folder.
pub fn webview_dirs(os: Os, home: &Path, env: &dyn Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    match os {
        Os::Mac => {
            let lib = home.join("Library");
            vec![
                lib.join("WebKit").join(BUNDLE_ID),
                lib.join("Caches").join(BUNDLE_ID),
                lib.join("HTTPStorages").join(BUNDLE_ID),
                lib.join("HTTPStorages").join(format!("{BUNDLE_ID}.binarycookies")),
                lib.join("Saved Application State")
                    .join(format!("{BUNDLE_ID}.savedState")),
            ]
        }
        Os::Windows => {
            let local = env("LOCALAPPDATA")
                .filter(|v| !v.trim().is_empty())
                .map_or_else(|| home.join("AppData").join("Local"), PathBuf::from);
            vec![local.join(BUNDLE_ID)]
        }
        Os::Linux => {
            let data = env("XDG_DATA_HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(".local").join("share"));
            let cache = env("XDG_CACHE_HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(".cache"));
            vec![data.join(BUNDLE_ID), cache.join(BUNDLE_ID)]
        }
    }
}

/// The confirmation word matches (trimmed, case-insensitive; spec §13).
pub fn confirm_ok(typed: &str, word: &str) -> bool {
    !word.trim().is_empty() && typed.trim().to_uppercase() == word.trim().to_uppercase()
}

/// The app's live parts, in the order reset needs them.
pub trait ResetHooks {
    /// A scan is running (here or in another process).
    fn scanning(&self) -> bool;
    /// Remove the daily schedule.
    fn remove_schedule(&mut self) -> Result<(), String>;
    /// Whether a schedule is still registered (verification).
    fn schedule_installed(&self) -> bool;
    /// Close the log files.
    fn close_logging(&mut self);
    /// Close the database connection.
    fn close_database(&mut self);
    /// Clear in-memory state (log lines, site status, seen set, cooldowns).
    fn clear_memory(&mut self);
}

/// What remained after a reset.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResetReport {
    /// Paths still present (data folder children, web-view data).
    pub remaining: Vec<PathBuf>,
    /// The schedule is still registered.
    pub schedule_left: bool,
    /// Errors met on the way (best effort: reset goes on).
    pub errors: Vec<String>,
}

impl ResetReport {
    /// Everything deleted and verified.
    pub fn clean(&self) -> bool {
        self.remaining.is_empty() && !self.schedule_left
    }
}

/// Why reset did not run.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ResetError {
    /// A scan is running.
    #[error("a scan is running")]
    ScanRunning,
    /// The confirmation word does not match.
    #[error("the confirmation word does not match")]
    NotConfirmed,
}

impl ResetError {
    /// Stable error code for the UI.
    pub fn code(&self) -> &'static str {
        match self {
            Self::ScanRunning => "SCAN_RUNNING",
            Self::NotConfirmed => "NOT_CONFIRMED",
        }
    }
}

/// Delete a file or folder; missing is fine.
fn remove_any(path: &Path) -> std::io::Result<()> {
    let r = match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(e) => Err(e),
    };
    match r {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Children of a folder (none if it does not exist).
fn children(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|rd| rd.filter_map(Result::ok).map(|e| e.path()).collect())
        .unwrap_or_default()
}

/// Reset everything (spec §13). `typed` must match `word`. Errors on the way
/// are collected, not fatal; the report says what remains.
pub fn reset_all(
    data_dir: &Path,
    outside: &[PathBuf],
    hooks: &mut dyn ResetHooks,
    typed: &str,
    word: &str,
) -> Result<ResetReport, ResetError> {
    if !confirm_ok(typed, word) {
        return Err(ResetError::NotConfirmed);
    }
    if hooks.scanning() {
        return Err(ResetError::ScanRunning);
    }
    let mut report = ResetReport::default();
    if let Err(e) = hooks.remove_schedule() {
        report.errors.push(format!("schedule: {e}"));
    }
    hooks.close_logging();
    hooks.close_database();
    for path in outside {
        if let Err(e) = remove_any(path) {
            report.errors.push(format!("{}: {e}", path.display()));
        }
    }
    for path in children(data_dir) {
        if let Err(e) = remove_any(&path) {
            report.errors.push(format!("{}: {e}", path.display()));
        }
    }
    hooks.clear_memory();
    if let Err(e) = std::fs::create_dir_all(data_dir) {
        report.errors.push(format!("{}: {e}", data_dir.display()));
    }
    report.remaining = children(data_dir);
    report.remaining.extend(outside.iter().filter(|p| p.exists()).cloned());
    report.schedule_left = hooks.schedule_installed();
    Ok(report)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// Records the hook calls.
    #[derive(Default)]
    struct Hooks {
        /// Calls in order.
        calls: Vec<&'static str>,
        /// Pretend a scan runs.
        scanning: bool,
        /// Pretend the schedule cannot be removed.
        stuck_schedule: bool,
    }

    impl ResetHooks for Hooks {
        fn scanning(&self) -> bool {
            self.scanning
        }
        fn remove_schedule(&mut self) -> Result<(), String> {
            self.calls.push("schedule");
            if self.stuck_schedule {
                Err("denied".into())
            } else {
                Ok(())
            }
        }
        fn schedule_installed(&self) -> bool {
            self.stuck_schedule
        }
        fn close_logging(&mut self) {
            self.calls.push("logging");
        }
        fn close_database(&mut self) {
            self.calls.push("database");
        }
        fn clear_memory(&mut self) {
            self.calls.push("memory");
        }
    }

    /// A data folder with every artifact, plus an outside web-view folder.
    fn filled() -> (tempfile::TempDir, PathBuf, Vec<PathBuf>) {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("JobFinder");
        std::fs::create_dir_all(&data).unwrap();
        for name in ARTIFACTS {
            if [CV_DIR, REPORTS_DIR, LOGS_DIR, WEBVIEW_DIR].contains(name) {
                std::fs::create_dir_all(data.join(name).join("sub")).unwrap();
                std::fs::write(data.join(name).join("sub").join("f"), "x").unwrap();
            } else {
                std::fs::write(data.join(name), "x").unwrap();
            }
        }
        std::fs::write(data.join("jobs.db-wal"), "x").unwrap();
        std::fs::write(data.join("scan_state.json.tmp"), "x").unwrap();
        let web = dir.path().join("WebKit").join(BUNDLE_ID);
        std::fs::create_dir_all(&web).unwrap();
        (dir, data, vec![web])
    }

    #[test]
    fn deletes_everything_in_order_and_verifies() {
        let (_d, data, outside) = filled();
        let mut h = Hooks::default();
        let r = reset_all(&data, &outside, &mut h, " delete ", "DELETE").unwrap();
        assert!(r.clean(), "{r:?}");
        assert!(r.errors.is_empty());
        assert_eq!(h.calls, ["schedule", "logging", "database", "memory"]);
        assert!(data.is_dir(), "empty folder left");
        assert_eq!(std::fs::read_dir(&data).unwrap().count(), 0);
        assert!(!outside[0].exists());
    }

    #[test]
    fn refusals_and_leftovers() {
        let (_d, data, outside) = filled();
        let mut h = Hooks::default();
        assert_eq!(
            reset_all(&data, &outside, &mut h, "DELET", "DELETE"),
            Err(ResetError::NotConfirmed)
        );
        assert_eq!(
            reset_all(&data, &outside, &mut h, "", ""),
            Err(ResetError::NotConfirmed)
        );
        h.scanning = true;
        assert_eq!(
            reset_all(&data, &outside, &mut h, "DELETE", "DELETE")
                .unwrap_err()
                .code(),
            "SCAN_RUNNING"
        );
        assert!(h.calls.is_empty(), "nothing touched");
        assert!(data.join(CONFIG_FILE).exists());
        let mut h = Hooks {
            stuck_schedule: true,
            ..Hooks::default()
        };
        let r = reset_all(&data, &outside, &mut h, "удалить", "УДАЛИТЬ").unwrap();
        assert!(!r.clean() && r.schedule_left);
        assert_eq!(r.errors, ["schedule: denied"]);
        assert!(r.remaining.is_empty());
    }

    #[test]
    fn artifact_names() {
        for n in [
            "config.json",
            "jobs.db-wal",
            "jobs.db-shm",
            "scan_state.json.tmp",
            "config.json.tmp",
            "cv",
            "reports",
        ] {
            assert!(is_known_artifact(n), "{n}");
        }
        for n in ["notes.txt", "jobs.db-x", "other.json"] {
            assert!(!is_known_artifact(n), "{n}");
        }
        assert!(confirm_ok("trinti", "TRINTI"));
        assert!(!confirm_ok("TRINT", "TRINTI"));
    }

    #[test]
    fn webview_locations() {
        let none = |_: &str| None;
        let mac = webview_dirs(Os::Mac, Path::new("/Users/a"), &none);
        assert!(mac.contains(&PathBuf::from(format!("/Users/a/Library/WebKit/{BUNDLE_ID}"))));
        let env = |k: &str| (k == "LOCALAPPDATA").then(|| "C:\\Users\\a\\AppData\\Local".to_string());
        assert_eq!(
            webview_dirs(Os::Windows, Path::new("C:\\Users\\a"), &env),
            [PathBuf::from("C:\\Users\\a\\AppData\\Local").join(BUNDLE_ID)]
        );
        let lin = webview_dirs(Os::Linux, Path::new("/home/a"), &none);
        assert_eq!(
            lin,
            [
                PathBuf::from("/home/a/.local/share").join(BUNDLE_ID),
                PathBuf::from("/home/a/.cache").join(BUNDLE_ID)
            ]
        );
    }
}
