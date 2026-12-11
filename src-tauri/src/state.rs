//! App state shared by commands, events and the close guard (plan M3).

use crate::logging::Logger;
use jf_engine::progress::Progress;
use jf_platform::constants::{DB_FILE, SCAN_LOCK_FILE};
use jf_store::Store;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Everything the commands share.
#[derive(Debug)]
pub struct AppState {
    /// The data folder.
    pub data_dir: PathBuf,
    /// The one database connection of this process.
    pub store: Arc<Mutex<Store>>,
    /// Set while this process runs a scan (close guard, D3).
    pub scanning: Arc<AtomicBool>,
    /// Log files.
    pub log: Logger,
    /// The full window (menus, tray, geometry) is up.
    pub ui_ready: Arc<AtomicBool>,
    /// The portal URL that last passed "Test" (only it can be added).
    pub tested_portal: Arc<Mutex<Option<String>>>,
    /// Progress of this process's running scan, for polling.
    pub progress: Arc<Mutex<Option<Arc<Progress>>>>,
}

impl AppState {
    /// Open the database in `data_dir`. Runs left `running` by a process that
    /// died are marked `interrupted` and old ads are archived, but only when
    /// no other process holds the scan lock (plan Architecture).
    pub fn open(data_dir: &Path) -> anyhow::Result<Self> {
        let mut store = Store::open(&data_dir.join(DB_FILE))?;
        if !jf_engine::lock::ScanLock::is_held(&data_dir.join(SCAN_LOCK_FILE)) {
            store.mark_interrupted()?;
            // Old ads move to the archive (D63); not fatal.
            let _ = store.archive_due(chrono::Local::now().naive_local());
        }
        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            store: Arc::new(Mutex::new(store)),
            scanning: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(Mutex::new(None)),
            log: Logger::new(data_dir),
            tested_portal: Arc::new(Mutex::new(None)),
            ui_ready: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Whether this process is scanning.
    pub fn is_scanning(&self) -> bool {
        self.scanning.load(Ordering::SeqCst)
    }
}

/// Marks this process as scanning while held; dropping it clears the mark,
/// whatever way the scan ends.
#[derive(Debug)]
pub struct ScanGuard {
    /// The shared flag.
    flag: Arc<AtomicBool>,
}

impl ScanGuard {
    /// Set the flag, or `None` if a scan is already running here.
    pub fn try_start(flag: &Arc<AtomicBool>) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| Self { flag: Arc::clone(flag) })
    }
}

impl Drop for ScanGuard {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn guard_is_exclusive_and_clears_on_drop() {
        let flag = Arc::new(AtomicBool::new(false));
        let g = ScanGuard::try_start(&flag).unwrap();
        assert!(flag.load(Ordering::SeqCst));
        assert!(ScanGuard::try_start(&flag).is_none());
        drop(g);
        assert!(!flag.load(Ordering::SeqCst));
        assert!(ScanGuard::try_start(&flag).is_some());
    }

    #[test]
    fn open_marks_dead_runs_interrupted() {
        let dir = tempfile::tempdir().unwrap();
        {
            let mut s = Store::open(&dir.path().join(DB_FILE)).unwrap();
            s.create_run("2026-12-08T09:00:00", "lt,eu").unwrap();
        }
        let state = AppState::open(dir.path()).unwrap();
        let run = state.store.lock().unwrap().get_run(1).unwrap().unwrap();
        assert_eq!(run.status, "interrupted");
        assert!(!state.is_scanning());
    }

    #[test]
    fn open_leaves_runs_of_a_live_scan_alone() {
        let dir = tempfile::tempdir().unwrap();
        {
            let mut s = Store::open(&dir.path().join(DB_FILE)).unwrap();
            s.create_run("2026-12-08T09:00:00", "lt,eu").unwrap();
        }
        let _held = jf_engine::lock::ScanLock::try_acquire(&dir.path().join(SCAN_LOCK_FILE)).unwrap();
        let state = AppState::open(dir.path()).unwrap();
        let run = state.store.lock().unwrap().get_run(1).unwrap().unwrap();
        assert_eq!(run.status, "running");
    }
}
