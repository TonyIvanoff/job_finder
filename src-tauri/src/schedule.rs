//! The scheduler target of this process (plan 8.1/8.2): OS, home, stable
//! executable path, user id, Linux backend and the data-folder override.

use jf_platform::constants::DATA_DIR_ENV;
use jf_platform::data_dir::Os;
use jf_platform::scheduler::{Target, current_uid, detect_linux_backend, stable_exe};
use std::path::PathBuf;

/// The target for this machine and executable; `None` without a home folder
/// or executable path.
pub fn target() -> Option<Target> {
    let os = Os::current();
    let key = if os == Os::Windows { "USERPROFILE" } else { "HOME" };
    let home = std::env::var_os(key).filter(|h| !h.is_empty()).map(PathBuf::from)?;
    let current = std::env::current_exe().ok()?;
    let env = |k: &str| std::env::var(k).ok();
    let mut t = Target::new(os, home, stable_exe(os, &current, &env));
    if os == Os::Mac {
        t.uid = current_uid();
    }
    if os == Os::Linux {
        t.linux = detect_linux_backend();
    }
    t.data_override = std::env::var_os(DATA_DIR_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    Some(t)
}
