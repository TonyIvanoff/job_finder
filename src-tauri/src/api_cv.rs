//! CV commands (spec §7, plan 8.2): upload (picked path or dropped bytes) →
//! extract → store → parse → suggested patch in `cv_profile.json`; apply
//! (with the user's edits, backup first); restore. The CV text is never
//! logged or returned — only what the parser found.

use crate::commands::CmdError;
use crate::state::AppState;
use jf_core::config::Config;
use jf_core::overrides::Overrides;
use jf_cv::extract::{MAX_CV_BYTES, extract_cv};
use jf_cv::parse::parse_cv;
use jf_cv::profile::{ApplyEdits, CvState, apply_patch, build_profile_patch, load_state, restore_backup, save_state};
use jf_cv::store::store_cv;
use jf_platform::constants::{CONFIG_BACKUP_FILE, CONFIG_FILE, CV_PROFILE_FILE};
use serde::Serialize;
use std::path::Path;
use tauri::State;

/// One matched skill group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct SkillGroupView {
    /// Group name (English key; translated in the UI).
    pub group: String,
    /// Terms found.
    pub terms: Vec<String>,
}

/// What the app knows about the uploaded CV.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct CvView {
    /// Uploaded file name.
    pub file_name: String,
    /// Upload time.
    pub uploaded_at: String,
    /// Whether its profile is applied.
    pub applied: bool,
    /// When.
    pub applied_at: Option<String>,
    /// "Restore previous settings" is possible.
    pub has_backup: bool,
    /// Job titles.
    pub titles: Vec<String>,
    /// Skill groups.
    pub skills: Vec<SkillGroupView>,
    /// Languages (working level).
    pub languages: Vec<String>,
    /// Languages at a basic level.
    pub basic_languages: Vec<String>,
    /// Years of experience.
    pub years: Option<u32>,
    /// Senior profile.
    pub senior: bool,
    /// City.
    pub city: Option<String>,
    /// Suggested search queries.
    pub queries: Vec<String>,
    /// Lithuanian query → English twin.
    pub query_twins: Vec<(String, String)>,
}

/// The view of a CV state.
fn view_of(s: &CvState, has_backup: bool) -> CvView {
    let p = &s.profile;
    CvView {
        file_name: s.file_name.clone(),
        uploaded_at: s.uploaded_at.clone(),
        applied: s.applied,
        applied_at: s.applied_at.clone(),
        has_backup,
        titles: p.titles.clone(),
        skills: p
            .skills
            .iter()
            .map(|h| SkillGroupView {
                group: h.group.clone(),
                terms: h.terms.clone(),
            })
            .collect(),
        languages: p.languages.clone(),
        basic_languages: p.basic_languages.clone(),
        years: p.years,
        senior: p.senior,
        city: p.city.clone(),
        queries: p.queries.clone(),
        query_twins: p.query_twins.clone(),
    }
}

/// A profile-file error as a command error.
fn perr(e: jf_cv::profile::ProfileError) -> CmdError {
    CmdError::new(e.code(), e)
}

/// The current effective config.
fn current_config(data_dir: &Path) -> Result<Config, CmdError> {
    Overrides::load(&data_dir.join(CONFIG_FILE))
        .and_then(|o| o.config())
        .map_err(|e| CmdError::new("CONFIG_ERROR", e))
}

/// The stored CV view, if a CV was uploaded.
pub fn view(data_dir: &Path) -> Result<Option<CvView>, CmdError> {
    let has_backup = data_dir.join(CONFIG_BACKUP_FILE).exists();
    Ok(load_state(&data_dir.join(CV_PROFILE_FILE))
        .map_err(perr)?
        .map(|s| view_of(&s, has_backup)))
}

/// Upload a CV: extract, store, parse, suggest. `now` = ISO time, `year` =
/// the current year (for experience).
pub fn upload(data_dir: &Path, name: &str, bytes: &[u8], now: &str, year: i32) -> Result<CvView, CmdError> {
    let (format, text) = extract_cv(name, bytes).map_err(|e| CmdError::new(e.code(), e))?;
    store_cv(data_dir, format, bytes).map_err(|e| CmdError::new("CV_STORE_ERROR", e))?;
    let profile = parse_cv(&text, year);
    let patch = build_profile_patch(&profile, &current_config(data_dir)?, None);
    let state = CvState {
        file_name: name.chars().take(200).collect(),
        uploaded_at: now.to_string(),
        profile,
        patch,
        applied: false,
        applied_at: None,
    };
    save_state(&data_dir.join(CV_PROFILE_FILE), &state).map_err(perr)?;
    Ok(view_of(&state, data_dir.join(CONFIG_BACKUP_FILE).exists()))
}

/// Apply the profile (with the user's edits, if any): backup, then patch.
pub fn apply(data_dir: &Path, edits: Option<&ApplyEdits>, now: &str) -> Result<CvView, CmdError> {
    let path = data_dir.join(CV_PROFILE_FILE);
    let mut state = load_state(&path)
        .map_err(perr)?
        .ok_or_else(|| CmdError::new("NO_CV", "no CV uploaded"))?;
    let patch = build_profile_patch(&state.profile, &current_config(data_dir)?, edits);
    apply_patch(&data_dir.join(CONFIG_FILE), &data_dir.join(CONFIG_BACKUP_FILE), &patch).map_err(perr)?;
    state.patch = patch;
    state.applied = true;
    state.applied_at = Some(now.to_string());
    save_state(&path, &state).map_err(perr)?;
    Ok(view_of(&state, true))
}

/// Put the settings from before the CV back.
pub fn restore(data_dir: &Path) -> Result<Option<CvView>, CmdError> {
    restore_backup(&data_dir.join(CONFIG_FILE), &data_dir.join(CONFIG_BACKUP_FILE)).map_err(perr)?;
    let path = data_dir.join(CV_PROFILE_FILE);
    if let Some(mut s) = load_state(&path).map_err(perr)? {
        s.applied = false;
        s.applied_at = None;
        save_state(&path, &s).map_err(perr)?;
    }
    view(data_dir)
}

/// Now as stored text and the current year.
fn now_and_year() -> (String, i32) {
    use chrono::Datelike;
    let now = chrono::Local::now();
    (now.format("%Y-%m-%dT%H:%M:%S").to_string(), now.year())
}

/// The uploaded CV, if any.
#[tauri::command]
pub fn cv_get(state: State<'_, AppState>) -> Result<Option<CvView>, CmdError> {
    view(&state.data_dir)
}

/// Upload a CV from a path the file dialog returned (size checked before
/// reading; ≤ 10 MB).
#[tauri::command]
pub fn cv_upload_path(state: State<'_, AppState>, path: String) -> Result<CvView, CmdError> {
    let p = Path::new(&path);
    let meta = std::fs::metadata(p).map_err(|e| CmdError::new("CV_UNREADABLE", e))?;
    if !meta.is_file() {
        return Err(CmdError::new("CV_UNREADABLE", "not a file"));
    }
    if meta.len() > MAX_CV_BYTES as u64 {
        return Err(CmdError::new("TOO_LARGE", "file larger than 10 MB"));
    }
    let bytes = std::fs::read(p).map_err(|e| CmdError::new("CV_UNREADABLE", e))?;
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (now, year) = now_and_year();
    upload(&state.data_dir, &name, &bytes, &now, year)
}

/// Upload a dropped CV (name + bytes; ≤ 10 MB).
#[tauri::command]
pub fn cv_upload_bytes(state: State<'_, AppState>, name: String, bytes: Vec<u8>) -> Result<CvView, CmdError> {
    let (now, year) = now_and_year();
    upload(&state.data_dir, &name, &bytes, &now, year)
}

/// Apply the CV profile with the review-screen edits.
#[tauri::command]
pub fn cv_apply(state: State<'_, AppState>, edits: Option<ApplyEdits>) -> Result<CvView, CmdError> {
    if state.is_scanning() {
        return Err(CmdError::new("SCAN_RUNNING", "a scan is running"));
    }
    apply(&state.data_dir, edits.as_ref(), &now_and_year().0)
}

/// Restore the settings from before the CV.
#[tauri::command]
pub fn cv_restore(state: State<'_, AppState>) -> Result<Option<CvView>, CmdError> {
    restore(&state.data_dir)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// The sample CV.
    const SAMPLE: &[u8] = include_bytes!("../../fixtures/cv/sample.txt");

    #[test]
    fn upload_apply_restore() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        assert_eq!(view(d).unwrap(), None);
        assert_eq!(apply(d, None, "t").unwrap_err().code, "NO_CV");
        let v = upload(d, "my cv.txt", SAMPLE, "2026-12-08T10:00:00", 2026).unwrap();
        assert!(!v.applied && !v.has_backup && v.senior);
        assert!(v.queries.contains(&"project manager".to_string()));
        assert!(d.join("cv/cv.txt").exists());
        assert!(!d.join("config.json").exists(), "upload alone changes no settings");
        let edits = ApplyEdits {
            queries: vec!["it project manager".into()],
            groups: vec![],
            custom_skills: vec!["jira".into()],
        };
        let v = apply(d, Some(&edits), "2026-12-08T10:05:00").unwrap();
        assert!(v.applied && v.has_backup);
        let cfg = current_config(d).unwrap();
        assert_eq!(cfg.keywords, ["it project manager"]);
        assert_eq!(cfg.profile.custom_skills, ["jira"]);
        let v = restore(d).unwrap().unwrap();
        assert!(!v.applied && !v.has_backup);
        assert!(current_config(d).unwrap().keywords.is_empty());
        assert_eq!(restore(d).unwrap_err().code, "NO_BACKUP");
        assert_eq!(
            upload(d, "cv.doc", b"x", "t", 2026).unwrap_err().code,
            "DOC_UNSUPPORTED"
        );
    }
}
