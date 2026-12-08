//! Log files (plan 8.1): `logs/app.log` (startup, errors) and `logs/scan.log`
//! (scan progress lines). Plain text, one timestamped line each; a file over
//! [`MAX_LOG_BYTES`] is moved to `<name>.1` (one old copy kept). Only
//! messages the app composes are logged: never CV text (CLAUDE.md
//! "Security"). Logging failures are ignored — a log never stops the app.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// Logs folder inside the data folder.
pub use jf_platform::reset::LOGS_DIR;
/// Application log.
pub const APP_LOG: &str = "app.log";
/// Scan log.
pub const SCAN_LOG: &str = "scan.log";
/// Rotate a log above this size.
pub const MAX_LOG_BYTES: u64 = 1024 * 1024;

/// The two log files of one process; cheap to clone.
#[derive(Debug, Clone)]
pub struct Logger {
    /// `logs/` (none = logging off, e.g. after reset closed it).
    dir: Arc<Mutex<Option<PathBuf>>>,
}

impl Logger {
    /// Log into `<data_dir>/logs/`.
    pub fn new(data_dir: &Path) -> Self {
        Self {
            dir: Arc::new(Mutex::new(Some(data_dir.join(LOGS_DIR)))),
        }
    }

    /// A logger that writes nothing.
    pub fn off() -> Self {
        Self {
            dir: Arc::new(Mutex::new(None)),
        }
    }

    /// Stop writing (reset, before deleting `logs/`).
    pub fn close(&self) {
        *self.dir.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// Write again into `<data_dir>/logs/` (after reset).
    pub fn reopen(&self, data_dir: &Path) {
        *self.dir.lock().unwrap_or_else(PoisonError::into_inner) = Some(data_dir.join(LOGS_DIR));
    }

    /// An app log line.
    pub fn app(&self, line: &str) {
        self.write(APP_LOG, line);
    }

    /// A scan log line.
    pub fn scan(&self, line: &str) {
        self.write(SCAN_LOG, line);
    }

    /// Append `line` to `file`, rotating first if it is too big.
    fn write(&self, file: &str, line: &str) {
        let guard = self.dir.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(dir) = guard.as_ref() else { return };
        let _ = append(
            dir,
            file,
            line,
            &chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        );
    }
}

/// One log line: stamp, then the text with line breaks flattened.
fn format_line(stamp: &str, line: &str) -> String {
    format!("{stamp} {}\n", line.replace(['\r', '\n'], " "))
}

/// Append a line to `dir/file`, rotating at [`MAX_LOG_BYTES`].
fn append(dir: &Path, file: &str, line: &str, stamp: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(file);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
        std::fs::rename(&path, dir.join(format!("{file}.1")))?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
    f.write_all(format_line(stamp, line).as_bytes())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn lines_rotation_and_close() {
        let dir = tempfile::tempdir().unwrap();
        let log = Logger::new(dir.path());
        log.app("started\nsecond line");
        log.scan("cvbankas «pm» page 1: 12");
        let app = std::fs::read_to_string(dir.path().join("logs/app.log")).unwrap();
        assert!(app.ends_with(" started second line\n"), "{app}");
        assert!(
            std::fs::read_to_string(dir.path().join("logs/scan.log"))
                .unwrap()
                .contains("page 1: 12")
        );
        let logs = dir.path().join("logs");
        std::fs::write(logs.join("scan.log"), vec![b'x'; (MAX_LOG_BYTES + 1) as usize]).unwrap();
        log.scan("after rotation");
        assert!(logs.join("scan.log.1").exists());
        assert!(
            std::fs::read_to_string(logs.join("scan.log"))
                .unwrap()
                .ends_with("after rotation\n")
        );
        log.close();
        log.app("ignored");
        assert!(
            !std::fs::read_to_string(logs.join("app.log"))
                .unwrap()
                .contains("ignored")
        );
        Logger::off().app("nothing");
    }
}
