//! # jf-platform
//!
//! OS integration: data-folder resolution (with the `JOBFINDER_HOME`
//! override), the daily scheduler (launchd / Task Scheduler / systemd+cron)
//! behind pure command builders taking an explicit `Os` parameter, opening
//! paths/URLs and the reset-leftovers list (spec §9, §13).

/// Product-wide constants (plan D16, CLAUDE.md "Naming").
///
/// Changing the working name means editing this module plus packaging
/// metadata — nothing else should hard-code these strings.
pub mod constants {
    /// Product name as shown to the user.
    pub const PRODUCT_NAME: &str = "JobFinder";

    /// Bundle identifier (placeholder; final before first release).
    pub const BUNDLE_ID: &str = "app.jobfinder.desktop";

    /// Data-folder name — must differ from the folder name in spec §2.1 (plan
    /// D4).
    pub const DATA_FOLDER_NAME: &str = "JobFinder";

    /// Environment variable that overrides the data folder location.
    pub const DATA_DIR_ENV: &str = "JOBFINDER_HOME";

    /// Scheduler task name: LaunchAgent label / Windows Task name.
    pub const SCHEDULER_TASK_NAME: &str = "app.jobfinder.daily";

    /// Scheduler systemd unit name (`jobfinder-daily.service` / `.timer`).
    pub const SCHEDULER_SYSTEMD_UNIT: &str = "jobfinder-daily";

    /// Name of the cross-process scan lock file inside the data folder.
    pub const SCAN_LOCK_FILE: &str = "scan.lock";

    /// Name of the transient scan-state file inside the data folder.
    pub const SCAN_STATE_FILE: &str = "scan_state.json";

    /// Name of the user-settings file inside the data folder.
    pub const CONFIG_FILE: &str = "config.json";

    /// Name of the SQLite database inside the data folder (spec §2.2).
    pub const DB_FILE: &str = "jobs.db";

    /// Name of the per-host cooldown file (spec §4).
    pub const COOLDOWN_FILE: &str = "cooldown.json";

    /// Name of the settings backup written before a CV profile is applied.
    pub const CONFIG_BACKUP_FILE: &str = "config.backup.json";

    /// Parsed CV + suggested patch + applied flag (spec §2.1).
    pub const CV_PROFILE_FILE: &str = "cv_profile.json";

    /// Folder holding the uploaded CV (`cv/cv.<ext>`, spec §7.1).
    pub const CV_DIR: &str = "cv";

    /// Folder of the CSV/HTML reports (spec §10).
    pub const REPORTS_DIR: &str = "reports";

    /// The newest HTML report inside [`REPORTS_DIR`].
    pub const LATEST_REPORT: &str = "latest.html";
}

pub mod data_dir;
pub mod open;
pub mod reset;
pub mod scheduler;

#[cfg(test)]
mod tests {
    use super::constants;

    #[test]
    fn naming_matches_claude_md() {
        // CLAUDE.md "Naming" is the contract; keep these in sync on purpose.
        assert_eq!(constants::PRODUCT_NAME, "JobFinder");
        assert_eq!(constants::BUNDLE_ID, "app.jobfinder.desktop");
        assert_eq!(constants::DATA_FOLDER_NAME, "JobFinder");
        assert_eq!(constants::DATA_DIR_ENV, "JOBFINDER_HOME");
        assert_eq!(constants::SCHEDULER_TASK_NAME, "app.jobfinder.daily");
        assert_eq!(constants::SCHEDULER_SYSTEMD_UNIT, "jobfinder-daily");
    }

    #[test]
    fn data_folder_name_differs_from_spec_name() {
        // Must differ from the spec §2.1 folder name (plan D4).
        assert_ne!(constants::DATA_FOLDER_NAME, "LT_Job_Scanner");
    }
}
