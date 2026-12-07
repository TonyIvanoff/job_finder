//! The cross-process scan lock (CLAUDE.md "one scan at a time across
//! processes"; plan Architecture): an exclusive lock on `scan.lock` in the
//! data folder, held for the whole scan by whichever process runs it (GUI,
//! CLI or scheduled run). The file itself stays; reset removes it.

use std::fs::File;
use std::path::{Path, PathBuf};

/// Why the lock could not be taken.
#[derive(Debug, thiserror::Error)]
pub enum LockError {
    /// Another scan holds it.
    #[error("a scan is already running")]
    Busy,
    /// The lock file could not be opened or locked.
    #[error("cannot lock {path}: {source}")]
    Io {
        /// The lock file.
        path: PathBuf,
        /// The I/O error.
        source: std::io::Error,
    },
}

/// A held scan lock; released when dropped (or when the process exits).
#[derive(Debug)]
pub struct ScanLock {
    /// The locked file; closing it releases the lock.
    _file: File,
}

impl ScanLock {
    /// Take the lock without waiting.
    pub fn try_acquire(path: &Path) -> Result<Self, LockError> {
        let io = |source| LockError::Io {
            path: path.to_path_buf(),
            source,
        };
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)
            .map_err(io)?;
        // Called through the trait: std's newer inherent `File::try_lock`
        // is above this workspace's minimum Rust version.
        match fs4::FileExt::try_lock(&file) {
            Ok(()) => Ok(Self { _file: file }),
            Err(fs4::TryLockError::WouldBlock) => Err(LockError::Busy),
            Err(fs4::TryLockError::Error(e)) => Err(io(e)),
        }
    }

    /// Whether a scan holds the lock right now (takes and releases it).
    pub fn is_held(path: &Path) -> bool {
        matches!(Self::try_acquire(path), Err(LockError::Busy))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn one_holder_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("scan.lock");
        assert!(!ScanLock::is_held(&p));
        let held = ScanLock::try_acquire(&p).unwrap();
        assert!(matches!(ScanLock::try_acquire(&p), Err(LockError::Busy)));
        assert!(ScanLock::is_held(&p));
        drop(held);
        assert!(!ScanLock::is_held(&p));
        assert!(p.exists(), "the file stays; reset removes it");
        assert!(matches!(
            ScanLock::try_acquire(&dir.path().join("missing/scan.lock")),
            Err(LockError::Io { .. })
        ));
    }
}
