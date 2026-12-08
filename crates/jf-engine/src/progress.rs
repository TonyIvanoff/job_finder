//! Live scan progress (spec §5 "Progress shown live", plan 6.3): phase,
//! elapsed time and the last 60 log lines, kept in memory for the window and
//! written to `scan_state.json` (at most once a second, atomically) so other
//! processes can show a scan they did not start. The file is written only
//! once the run has started (the scan holds the lock), and removed when the
//! scan ends, so a scan refused at the lock never touches another one's file.

use crate::scan::{Phase, ScanEvent};
use chrono::{DateTime, Utc};
use jf_net::clock::Clock;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::time::Instant;

/// Log lines kept (spec §5).
pub const MAX_LINES: usize = 60;

/// Shortest gap between two writes of `scan_state.json`.
const WRITE_EVERY: Duration = Duration::from_secs(1);

/// A snapshot of a running scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct ProgressState {
    /// The run id, once the run row exists.
    #[ts(type = "number | null")]
    pub run_id: Option<i64>,
    /// Current phase.
    pub phase: Option<Phase>,
    /// When the scan started (UTC, RFC 3339).
    pub started_at: String,
    /// Seconds since the start, as of the last update.
    #[ts(type = "number")]
    pub elapsed_secs: u64,
    /// The last [`MAX_LINES`] log lines, oldest first.
    #[ts(type = "Array<string>")]
    pub lines: VecDeque<String>,
}

/// Collects progress events of one scan.
pub struct Progress {
    /// The snapshot.
    state: Mutex<ProgressState>,
    /// Start, monotonic.
    started: Instant,
    /// Time source.
    clock: Arc<dyn Clock>,
    /// `scan_state.json`, if it is written.
    path: Option<PathBuf>,
    /// When the file was last written.
    last_write: Mutex<Option<Instant>>,
}

impl std::fmt::Debug for Progress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Progress")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

/// Write `text` to `path` through a temporary file and a rename.
fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)
}

impl Progress {
    /// Start tracking a scan; `path` = `scan_state.json` (or none).
    pub fn new(clock: Arc<dyn Clock>, path: Option<PathBuf>) -> Self {
        let started_at: DateTime<Utc> = clock.wall();
        Self {
            state: Mutex::new(ProgressState {
                run_id: None,
                phase: None,
                started_at: started_at.to_rfc3339(),
                elapsed_secs: 0,
                lines: VecDeque::new(),
            }),
            started: clock.now(),
            clock,
            path,
            last_write: Mutex::new(None),
        }
    }

    /// Record an event; writes the file if a second has passed since the
    /// last write (phase changes are written at once).
    pub fn on(&self, e: &ScanEvent) {
        let now = self.clock.now();
        let snapshot = {
            let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            s.elapsed_secs = now.saturating_duration_since(self.started).as_secs();
            match e {
                ScanEvent::Started { run_id } => s.run_id = Some(*run_id),
                ScanEvent::Phase(p) => s.phase = Some(*p),
                ScanEvent::Log(line) => {
                    if s.lines.len() >= MAX_LINES {
                        s.lines.pop_front();
                    }
                    s.lines.push_back(line.clone());
                }
            }
            s.clone()
        };
        let Some(path) = &self.path else { return };
        if snapshot.run_id.is_none() {
            return;
        }
        let mut last = self.last_write.lock().unwrap_or_else(PoisonError::into_inner);
        let due = matches!(e, ScanEvent::Phase(_) | ScanEvent::Started { .. })
            || last.is_none_or(|t| now.saturating_duration_since(t) >= WRITE_EVERY);
        if due {
            if let Ok(text) = serde_json::to_string(&snapshot) {
                // Best effort: progress for other windows only.
                let _ = write_atomic(path, &text);
            }
            *last = Some(now);
        }
    }

    /// The current snapshot (elapsed time brought up to date).
    pub fn snapshot(&self) -> ProgressState {
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner).clone();
        s.elapsed_secs = self.clock.now().saturating_duration_since(self.started).as_secs();
        s
    }

    /// The scan ended: remove `scan_state.json` (only if this scan started
    /// a run, so the file is its own).
    pub fn finish(&self) {
        let started = self
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .run_id
            .is_some();
        if let (Some(path), true) = (&self.path, started) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Read another process's `scan_state.json`; `None` if missing or broken.
pub fn read_scan_state(path: &Path) -> Option<ProgressState> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use chrono::TimeZone;
    use jf_net::clock::FakeClock;

    #[tokio::test(start_paused = true)]
    async fn ring_elapsed_and_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scan_state.json");
        let clock = FakeClock::new(Utc.with_ymd_and_hms(2026, 12, 8, 9, 0, 0).unwrap());
        let p = Progress::new(Arc::new(clock.clone()), Some(path.clone()));
        p.on(&ScanEvent::Log("before the lock".into()));
        assert!(!path.exists(), "nothing written before the run starts");
        p.on(&ScanEvent::Started { run_id: 7 });
        let on_disk = read_scan_state(&path).unwrap();
        assert_eq!(
            (on_disk.run_id, on_disk.started_at.as_str()),
            (Some(7), "2026-12-08T09:00:00+00:00")
        );
        p.on(&ScanEvent::Phase(Phase::Collect));
        for i in 0..70 {
            p.on(&ScanEvent::Log(format!("line {i}")));
        }
        // Within the same second: lines are not written yet.
        assert_eq!(read_scan_state(&path).unwrap().lines, ["before the lock"]);
        clock.sleep(Duration::from_secs(65)).await;
        p.on(&ScanEvent::Log("late".into()));
        let s = read_scan_state(&path).unwrap();
        assert_eq!(s.lines.len(), MAX_LINES);
        assert_eq!(s.lines.front().map(String::as_str), Some("line 11"));
        assert_eq!(s.lines.back().map(String::as_str), Some("late"));
        assert_eq!(s.elapsed_secs, 65);
        assert_eq!(s.phase, Some(Phase::Collect));
        assert_eq!(p.snapshot(), s);
        p.finish();
        assert!(!path.exists());
        assert_eq!(read_scan_state(&path), None);
        std::fs::write(&path, "{").unwrap();
        assert_eq!(read_scan_state(&path), None);
    }

    #[test]
    fn refused_scan_leaves_others_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scan_state.json");
        std::fs::write(&path, "{}").unwrap();
        let clock = FakeClock::new(Utc.with_ymd_and_hms(2026, 12, 8, 9, 0, 0).unwrap());
        let p = Progress::new(Arc::new(clock), Some(path.clone()));
        p.on(&ScanEvent::Log("warning".into()));
        p.finish();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}");
    }

    #[test]
    fn without_file() {
        let clock = FakeClock::new(Utc.with_ymd_and_hms(2026, 12, 8, 9, 0, 0).unwrap());
        let p = Progress::new(Arc::new(clock), None);
        p.on(&ScanEvent::Log("x".into()));
        assert_eq!(p.snapshot().lines, ["x"]);
        p.finish();
    }
}
