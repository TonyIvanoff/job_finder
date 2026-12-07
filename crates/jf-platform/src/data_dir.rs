//! The data folder (spec §2.1, plan task 7.1).
//!
//! | OS | Location |
//! |---|---|
//! | macOS | `~/Library/Application Support/JobFinder` |
//! | Windows | `%APPDATA%\JobFinder` (fallback `<home>\AppData\Roaming\JobFinder`) |
//! | Linux | `$XDG_DATA_HOME/JobFinder` (absolute only; default `~/.local/share/JobFinder`) |
//!
//! A non-empty `JOBFINDER_HOME` overrides all of them. [`data_dir`] is a pure
//! builder taking the OS, an environment lookup and the home folder, so every
//! OS is tested on any machine (plan D28); [`resolve`] applies it to the
//! running process and creates the folder.

use crate::constants::{DATA_DIR_ENV, DATA_FOLDER_NAME};
use std::path::{Path, PathBuf};

/// The operating systems JobFinder supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    /// macOS.
    Mac,
    /// Windows.
    Windows,
    /// Linux.
    Linux,
}

impl Os {
    /// The OS this build runs on (non-Windows, non-macOS counts as Linux).
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

/// A non-empty environment value.
fn non_empty(env: &dyn Fn(&str) -> Option<String>, key: &str) -> Option<String> {
    env(key).filter(|v| !v.trim().is_empty())
}

/// The data folder for `os`, given an environment lookup and the home
/// folder. `None` only when nothing can be resolved (no override, no OS
/// variable and no home).
pub fn data_dir(os: Os, env: &dyn Fn(&str) -> Option<String>, home: Option<&Path>) -> Option<PathBuf> {
    if let Some(over) = non_empty(env, DATA_DIR_ENV) {
        return Some(PathBuf::from(over));
    }
    let base = match os {
        Os::Mac => home?.join("Library").join("Application Support"),
        Os::Windows => match non_empty(env, "APPDATA") {
            Some(a) => PathBuf::from(a),
            None => home?.join("AppData").join("Roaming"),
        },
        Os::Linux => match non_empty(env, "XDG_DATA_HOME").map(PathBuf::from) {
            Some(x) if x.is_absolute() => x,
            _ => home?.join(".local").join("share"),
        },
    };
    Some(base.join(DATA_FOLDER_NAME))
}

/// The home folder from the process environment (`HOME`, or `USERPROFILE`
/// on Windows).
fn home_dir(os: Os) -> Option<PathBuf> {
    let key = if os == Os::Windows { "USERPROFILE" } else { "HOME" };
    std::env::var_os(key).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Why the data folder is unavailable.
#[derive(Debug, thiserror::Error)]
pub enum DataDirError {
    /// Neither an override nor a home folder is known.
    #[error("cannot determine the data folder (no home folder)")]
    Unknown,
    /// The folder could not be created.
    #[error("cannot create {path}: {source}")]
    Create {
        /// The folder.
        path: PathBuf,
        /// The I/O error.
        source: std::io::Error,
    },
}

/// The running process's data folder, created if missing.
pub fn resolve() -> Result<PathBuf, DataDirError> {
    let os = Os::current();
    let env = |k: &str| std::env::var(k).ok();
    let dir = data_dir(os, &env, home_dir(os).as_deref()).ok_or(DataDirError::Unknown)?;
    std::fs::create_dir_all(&dir).map_err(|source| DataDirError::Create {
        path: dir.clone(),
        source,
    })?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use std::collections::HashMap;

    /// An environment from pairs.
    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let m: HashMap<String, String> = pairs.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
        move |k| m.get(k).cloned()
    }

    #[test]
    fn per_os_defaults() {
        let home = Path::new("/home/u");
        let none = env(&[]);
        assert_eq!(
            data_dir(Os::Mac, &none, Some(home)).unwrap(),
            Path::new("/home/u/Library/Application Support/JobFinder")
        );
        assert_eq!(
            data_dir(Os::Linux, &none, Some(home)).unwrap(),
            Path::new("/home/u/.local/share/JobFinder")
        );
        assert_eq!(
            data_dir(Os::Windows, &none, Some(home)).unwrap(),
            home.join("AppData").join("Roaming").join("JobFinder")
        );
        assert_eq!(data_dir(Os::Mac, &none, None), None);
    }

    #[test]
    fn os_variables() {
        let home = Path::new("/home/u");
        let e = env(&[("APPDATA", r"C:\Users\u\AppData\Roaming"), ("XDG_DATA_HOME", "/data")]);
        assert_eq!(
            data_dir(Os::Windows, &e, None).unwrap(),
            PathBuf::from(r"C:\Users\u\AppData\Roaming").join("JobFinder")
        );
        assert_eq!(
            data_dir(Os::Linux, &e, Some(home)).unwrap(),
            Path::new("/data/JobFinder")
        );
        let relative = env(&[("XDG_DATA_HOME", "rel/dir")]);
        assert_eq!(
            data_dir(Os::Linux, &relative, Some(home)).unwrap(),
            Path::new("/home/u/.local/share/JobFinder")
        );
    }

    #[test]
    fn override_wins_unless_blank() {
        let e = env(&[("JOBFINDER_HOME", "/tmp/jf"), ("APPDATA", "C:/x")]);
        for os in [Os::Mac, Os::Windows, Os::Linux] {
            assert_eq!(data_dir(os, &e, None).unwrap(), Path::new("/tmp/jf"));
        }
        let blank = env(&[("JOBFINDER_HOME", "  ")]);
        assert_eq!(
            data_dir(Os::Mac, &blank, Some(Path::new("/h"))).unwrap(),
            Path::new("/h/Library/Application Support/JobFinder")
        );
    }

    #[test]
    fn current_os_on_this_machine() {
        if cfg!(target_os = "macos") {
            assert_eq!(Os::current(), Os::Mac);
        }
    }
}
