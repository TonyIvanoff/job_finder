//! What the UI and the CLI may open outside the app (CLAUDE.md "Security",
//! spec §10, plan 7.3): job links (absolute http/https with a host) and three
//! fixed data-folder targets — the folder, the latest HTML report and the
//! config file. Everything is checked here, in Rust; the page only names a
//! kind. [`open_command`] builds the OS command for the CLI (pure, per OS).

use crate::constants::{CONFIG_FILE, LATEST_REPORT, REPORTS_DIR};
use crate::data_dir::Os;
use std::path::{Path, PathBuf};

/// Why a target cannot be opened. `code()` gives the UI code.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum OpenError {
    /// Not an http(s) URL with a host.
    #[error("not an http(s) URL")]
    BadUrl,
    /// Unknown target kind.
    #[error("unknown target: {0}")]
    BadTarget(String),
    /// The file or folder does not exist (e.g. no report yet).
    #[error("not found: {0}")]
    NotFound(PathBuf),
}

impl OpenError {
    /// Stable error code for the UI.
    pub fn code(&self) -> &'static str {
        match self {
            Self::BadUrl => "BAD_URL",
            Self::BadTarget(_) => "BAD_TARGET",
            Self::NotFound(_) => "NOT_FOUND",
        }
    }
}

/// A checked thing to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Openable {
    /// A web link.
    Url(String),
    /// A file or folder.
    Path(PathBuf),
}

/// An absolute http/https URL with a host, normalised; else `BadUrl`.
pub fn checked_url(url: &str) -> Result<String, OpenError> {
    let u = url::Url::parse(url.trim()).map_err(|_| OpenError::BadUrl)?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none_or(str::is_empty) {
        return Err(OpenError::BadUrl);
    }
    Ok(u.to_string())
}

/// The path of a fixed data-folder target: `data_folder`, `report`
/// (`reports/latest.html`) or `config` (`config.json`).
pub fn target_path(kind: &str, data_dir: &Path) -> Result<PathBuf, OpenError> {
    match kind {
        "data_folder" => Ok(data_dir.to_path_buf()),
        "report" => Ok(data_dir.join(REPORTS_DIR).join(LATEST_REPORT)),
        "config" => Ok(data_dir.join(CONFIG_FILE)),
        other => Err(OpenError::BadTarget(other.to_string())),
    }
}

/// Check a request: `kind = "url"` with `url`, or a fixed target that must
/// exist (`NOT_FOUND` otherwise).
pub fn resolve(kind: &str, url: Option<&str>, data_dir: &Path) -> Result<Openable, OpenError> {
    if kind == "url" {
        return checked_url(url.unwrap_or_default()).map(Openable::Url);
    }
    let path = target_path(kind, data_dir)?;
    if path.exists() {
        Ok(Openable::Path(path))
    } else {
        Err(OpenError::NotFound(path))
    }
}

/// Create `config.json` as `{}` (no overrides) if missing, so "open the
/// config file" always has a file to open (D47).
pub fn ensure_config(data_dir: &Path) -> std::io::Result<()> {
    let path = data_dir.join(CONFIG_FILE);
    if !path.exists() {
        std::fs::create_dir_all(data_dir)?;
        std::fs::write(path, "{}\n")?;
    }
    Ok(())
}

/// The command that opens a path or URL in the OS default app.
pub fn open_command(os: Os, target: &Openable) -> (String, Vec<String>) {
    let arg = match target {
        Openable::Url(u) => u.clone(),
        Openable::Path(p) => p.to_string_lossy().into_owned(),
    };
    let program = match os {
        Os::Mac => "open",
        Os::Windows => "explorer",
        Os::Linux => "xdg-open",
    };
    (program.to_string(), vec![arg])
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn urls() {
        assert_eq!(
            checked_url(" https://www.cvbankas.lt/x/1-2 ").unwrap(),
            "https://www.cvbankas.lt/x/1-2"
        );
        assert!(checked_url("http://remoteok.com/a").is_ok());
        for bad in [
            "",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "ftp://x.lt/a",
            "https://",
            "/relative",
            "data:text/html,x",
        ] {
            assert_eq!(checked_url(bad), Err(OpenError::BadUrl), "{bad}");
        }
    }

    #[test]
    fn fixed_targets() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        assert_eq!(resolve("data_folder", None, d), Ok(Openable::Path(d.to_path_buf())));
        let report = d.join("reports").join("latest.html");
        assert_eq!(resolve("report", None, d), Err(OpenError::NotFound(report.clone())));
        assert_eq!(resolve("report", None, d).unwrap_err().code(), "NOT_FOUND");
        std::fs::create_dir_all(report.parent().unwrap()).unwrap();
        std::fs::write(&report, "x").unwrap();
        assert_eq!(resolve("report", None, d), Ok(Openable::Path(report)));
        assert!(resolve("config", None, d).is_err());
        ensure_config(d).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("config.json")).unwrap(), "{}\n");
        std::fs::write(d.join("config.json"), "{\"a\":1}").unwrap();
        ensure_config(d).unwrap();
        assert_eq!(
            std::fs::read_to_string(d.join("config.json")).unwrap(),
            "{\"a\":1}",
            "kept"
        );
        assert_eq!(resolve("config", None, d), Ok(Openable::Path(d.join("config.json"))));
        assert_eq!(
            resolve("url", Some("https://x.lt/1"), d),
            Ok(Openable::Url("https://x.lt/1".into()))
        );
        assert_eq!(resolve("url", None, d), Err(OpenError::BadUrl));
        // The page cannot name a path: only the three kinds exist.
        for bad in ["../etc/passwd", "/etc/passwd", "cv", "jobs.db", ""] {
            assert_eq!(resolve(bad, None, d).unwrap_err().code(), "BAD_TARGET", "{bad}");
        }
    }

    #[test]
    fn commands_per_os() {
        let p = Openable::Path("/x/latest.html".into());
        assert_eq!(
            open_command(Os::Mac, &p),
            ("open".into(), vec!["/x/latest.html".into()])
        );
        assert_eq!(open_command(Os::Linux, &p).0, "xdg-open");
        let u = Openable::Url("https://x.lt/".into());
        assert_eq!(
            open_command(Os::Windows, &u),
            ("explorer".into(), vec!["https://x.lt/".into()])
        );
    }
}
