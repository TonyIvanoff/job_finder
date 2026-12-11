//! Tauri commands of the thin Mac slice (plan M3): `app_info`,
//! `get_scan_state`, `scan_start`, `get_results`. Errors reach the UI as
//! `{code, detail}` with stable codes.

use crate::runner::{Sink, scan_and_report};
use crate::state::{AppState, ScanGuard};
use jf_core::config::Config;
use jf_core::overrides::Overrides;
use jf_engine::lock::ScanLock;
use jf_engine::progress::{Progress, ProgressState, read_scan_state};
use jf_engine::scan::ScanEvent;
use jf_net::clock::{Clock, SystemClock};
use jf_platform::constants::{self, CONFIG_FILE, SCAN_LOCK_FILE, SCAN_STATE_FILE};
use jf_store::queries::ResultWithJob;
use serde::Serialize;
use std::path::Path;
use std::sync::{Arc, PoisonError};
use tauri::{AppHandle, Emitter, Manager, State};

/// Event: one progress item (a [`ScanEvent`]).
pub const EV_PROGRESS: &str = "scan://progress";
/// Event: the scan ended ([`Finished`]).
pub const EV_FINISHED: &str = "scan://finished";

/// An error as the UI sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct CmdError {
    /// Stable code, translated by the UI.
    pub code: String,
    /// Technical detail (English, for logs and tooltips).
    pub detail: String,
}

impl CmdError {
    /// An error with a code and detail.
    pub fn new(code: &str, detail: impl ToString) -> Self {
        Self {
            code: code.to_string(),
            detail: detail.to_string(),
        }
    }
}

/// Basic app information for the UI header / diagnostics.
#[derive(Debug, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppInfo {
    /// Product name.
    pub name: String,
    /// App version.
    pub version: String,
    /// Bundle id.
    pub identifier: String,
    /// OS name.
    pub os: String,
    /// `Some` when `JOBFINDER_HOME` overrides the data folder.
    pub data_dir_override: Option<String>,
    /// The data folder in use (shown in Settings → Files).
    pub data_dir: String,
}

/// Name, version, bundle id, OS and the `JOBFINDER_HOME` override (if any).
#[tauri::command]
pub fn app_info(app: AppHandle, state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        name: constants::PRODUCT_NAME.to_string(),
        version: app.package_info().version.to_string(),
        identifier: constants::BUNDLE_ID.to_string(),
        os: std::env::consts::OS.to_string(),
        data_dir_override: std::env::var(constants::DATA_DIR_ENV).ok().filter(|v| !v.is_empty()),
        data_dir: state.data_dir.display().to_string(),
    }
}

/// Whether a scan is running (here or in another process) and how far it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct ScanState {
    /// This window's process is scanning.
    pub scanning: bool,
    /// Another process (CLI, scheduled run) holds the scan lock.
    pub other_process: bool,
    /// Phase, elapsed time and last log lines of the running scan (ours, or
    /// the other process's `scan_state.json`).
    pub progress: Option<ProgressState>,
}

/// The scan state, for polling (D2).
#[tauri::command]
pub fn get_scan_state(state: State<'_, AppState>) -> ScanState {
    let scanning = state.is_scanning();
    let other_process = !scanning && ScanLock::is_held(&state.data_dir.join(SCAN_LOCK_FILE));
    let progress = if scanning {
        state
            .progress
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|p| p.snapshot())
    } else if other_process {
        read_scan_state(&state.data_dir.join(SCAN_STATE_FILE))
    } else {
        None
    };
    ScanState {
        scanning,
        other_process,
        progress,
    }
}

/// How a scan ended, sent as [`EV_FINISHED`].
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct Finished {
    /// The run id, if the scan saved.
    #[ts(type = "number | null")]
    pub run_id: Option<i64>,
    /// Shown jobs.
    pub shown: usize,
    /// New shown jobs.
    pub new: usize,
    /// The error, if it failed.
    pub error: Option<CmdError>,
}

/// The user's settings: defaults + `config.json` overrides.
fn load_config(data_dir: &Path) -> Result<Config, CmdError> {
    Overrides::load(&data_dir.join(CONFIG_FILE))
        .and_then(|o| o.config())
        .map_err(|e| CmdError::new("CONFIG_ERROR", e))
}

/// Start a scan in the background. Progress arrives as [`EV_PROGRESS`]
/// events, the end as [`EV_FINISHED`].
#[tauri::command]
pub fn scan_start(app: AppHandle) -> Result<(), CmdError> {
    start_scan(&app, None)
}

/// Start a scan in the background (button, menu, tray, forwarded scheduled
/// run). `done` runs after the scan ended and its result was emitted (the
/// scheduled headless run exits there). A notification is shown at the end.
pub fn start_scan(app: &AppHandle, done: Option<Box<dyn FnOnce(i32) + Send>>) -> Result<(), CmdError> {
    let app = app.clone();
    let state = app.state::<AppState>();
    let cfg = load_config(&state.data_dir)?;
    if cfg.keywords.iter().all(|k| k.trim().is_empty()) {
        return Err(CmdError::new("NO_KEYWORDS", "no search queries"));
    }
    let lock_path = state.data_dir.join(SCAN_LOCK_FILE);
    let guard = ScanGuard::try_start(&state.scanning)
        .ok_or_else(|| CmdError::new("SCAN_RUNNING", "a scan is already running"))?;
    if ScanLock::is_held(&lock_path) {
        return Err(CmdError::new("SCAN_RUNNING", "a scan is running in another process"));
    }
    let data_dir = state.data_dir.clone();
    let store = Arc::clone(&state.store);
    let log = state.log.clone();
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let progress = Arc::new(Progress::new(Arc::clone(&clock), Some(data_dir.join(SCAN_STATE_FILE))));
    let slot = Arc::clone(&state.progress);
    *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&progress));
    tauri::async_runtime::spawn(async move {
        let _guard = guard;
        let sink: Sink = {
            let (app, progress) = (app.clone(), Arc::clone(&progress));
            let log = log.clone();
            Arc::new(move |e: ScanEvent| {
                progress.on(&e);
                if let ScanEvent::Log(line) = &e {
                    log.scan(line);
                }
                let _ = app.emit(EV_PROGRESS, e);
            })
        };
        let result = scan_and_report(&cfg, &data_dir, &store, clock, sink).await;
        progress.finish();
        *slot.lock().unwrap_or_else(PoisonError::into_inner) = None;
        let finished = match result {
            Ok(out) => Finished {
                run_id: Some(out.run_id),
                shown: out.stats.shown,
                new: out.stats.new,
                error: None,
            },
            Err(e) => Finished {
                run_id: None,
                shown: 0,
                new: 0,
                error: Some(e),
            },
        };
        let code = i32::from(finished.error.is_some());
        if let Some(text) = finished_text(&cfg, &finished) {
            crate::actions::notify(&app, &text);
        }
        let _ = app.emit(EV_FINISHED, finished);
        if let Some(done) = done {
            done(code);
        }
    });
    Ok(())
}

/// The notification text for a finished scan (none if it failed).
fn finished_text(cfg: &Config, f: &Finished) -> Option<String> {
    f.error
        .is_none()
        .then(|| jf_engine::report::notification_text(jf_engine::report::lang_code(cfg), f.shown, f.new))
}

/// Open something outside the app (checked in Rust, `jf_platform::open`):
/// `url` (a job link, http/https only) or a fixed data-folder target —
/// `data_folder`, `report` (latest HTML report) or `config` (created as `{}`
/// if missing). A missing target → `NOT_FOUND`.
#[tauri::command]
pub fn open_target(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: String,
    url: Option<String>,
) -> Result<(), CmdError> {
    crate::actions::open_kind(&app, &state.data_dir, &kind, url.as_deref())
}

/// One result for the Results list.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct ResultItem {
    /// Job id.
    pub job_id: String,
    /// Title.
    pub title: String,
    /// Company.
    pub company: String,
    /// Job URL.
    pub url: String,
    /// Source key.
    pub site: String,
    /// Listing details.
    pub details: String,
    /// TOPSIS score, 0–1.
    pub score: f64,
    /// Fit, 0–1.
    pub fit: f64,
    /// Monthly gross salary low bound, EUR.
    pub sal_lo: Option<u32>,
    /// Monthly gross salary high bound, EUR.
    pub sal_hi: Option<u32>,
    /// Converted from net (shown with "≈").
    pub sal_net: Option<bool>,
    /// Never seen before this run.
    pub is_new: bool,
    /// `lt` or `eu`.
    pub region: String,
    /// Location text of the source.
    pub geo: String,
    /// First seen (any scan).
    pub first_seen: String,
    /// Last seen (any scan).
    pub last_seen: String,
    /// Where to apply: the ad's apply / send-CV link, else the ad itself.
    pub apply_url: String,
    /// The user's favourite.
    pub favourite: bool,
    /// The user's status: `applied` / `rejected`; empty = none.
    pub status: String,
    /// When it was archived; empty = not archived.
    pub archived_at: String,
    /// Fit breakdown and tags.
    pub analysis: AnalysisView,
}

/// The stored analysis of a result (spec §2.3), as the job card shows it.
/// Missing parts stay empty / 0 (older or partial rows).
#[derive(Debug, Clone, Default, PartialEq, Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(default)]
#[ts(export)]
pub struct AnalysisView {
    /// Matched skill group → terms found.
    pub matched: std::collections::BTreeMap<String, Vec<String>>,
    /// Skill groups with no term found.
    pub missing: Vec<String>,
    /// Flags (stored English text).
    pub flags: Vec<String>,
    /// The user's own skills found.
    pub custom: Vec<String>,
    /// Role component, 0–1.
    pub role: f64,
    /// Skills component, 0–1.
    pub skills: f64,
    /// Language component, 0–1.
    pub lang: f64,
    /// Seniority component, 0–1.
    pub sen: f64,
}

/// Parse the stored analysis JSON; anything unreadable gives an empty view.
pub fn analysis_view(json: &str) -> AnalysisView {
    serde_json::from_str(json).unwrap_or_default()
}

/// The shown results of a run.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct Results {
    /// The run, or `None` before the first completed scan.
    #[ts(type = "number | null")]
    pub run_id: Option<i64>,
    /// Shown jobs, best score first.
    pub items: Vec<ResultItem>,
}

/// A stored result as a list item. The apply link falls back to the ad's
/// URL when the source named none.
pub fn item_of(r: ResultWithJob) -> ResultItem {
    let apply_url = if r.job.apply_url.is_empty() {
        r.job.url.clone()
    } else {
        r.job.apply_url
    };
    ResultItem {
        job_id: r.result.job_id,
        title: r.job.title,
        company: r.job.company,
        url: r.job.url,
        apply_url,
        favourite: r.job.favourite,
        status: r.job.status,
        archived_at: r.job.archived_at,
        site: r.job.site,
        details: r.job.details,
        score: r.result.score,
        fit: r.result.fit,
        sal_lo: r.result.sal_lo,
        sal_hi: r.result.sal_hi,
        sal_net: r.result.sal_net,
        is_new: r.result.is_new,
        region: r.result.region,
        geo: r.result.geo,
        first_seen: r.job.first_seen,
        last_seen: r.job.last_seen,
        analysis: analysis_view(&r.result.analysis_json),
    }
}

/// The shown results, best score first.
pub fn shown_items(rows: Vec<ResultWithJob>) -> Vec<ResultItem> {
    let mut items: Vec<ResultItem> = rows.into_iter().filter(|r| r.result.shown).map(item_of).collect();
    items.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.title.cmp(&b.title)));
    items
}

/// Results of a run (default: the latest completed one).
#[tauri::command]
pub fn get_results(state: State<'_, AppState>, run_id: Option<i64>) -> Result<Results, CmdError> {
    let store = state.store.lock().unwrap_or_else(PoisonError::into_inner);
    let db = |e: jf_store::StoreError| CmdError::new(e.code(), e);
    let run_id = match run_id {
        Some(id) => Some(id),
        None => store.latest_done_run().map_err(db)?,
    };
    let items = match run_id {
        Some(id) => shown_items(store.run_results(id).map_err(db)?),
        None => Vec::new(),
    };
    Ok(Results { run_id, items })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use jf_store::queries::{JobListing, StoredResult};

    /// A stored row.
    fn row(id: &str, score: f64, shown: bool) -> ResultWithJob {
        ResultWithJob {
            result: StoredResult {
                run_id: 1,
                job_id: id.into(),
                score,
                fit: 0.5,
                sal_lo: None,
                sal_hi: None,
                sal_net: None,
                shown,
                is_new: true,
                drop_reason: None,
                region: "lt".into(),
                geo: String::new(),
                analysis_json: "{}".into(),
            },
            job: JobListing {
                title: format!("T{id}"),
                company: String::new(),
                url: format!("https://a.lt/{id}"),
                site: "a".into(),
                details: String::new(),
                first_seen: String::new(),
                last_seen: String::new(),
                apply_url: if id == "2" {
                    "https://a.lt/apply/2".into()
                } else {
                    String::new()
                },
                favourite: id == "2",
                status: String::new(),
                archived_at: String::new(),
            },
        }
    }

    #[test]
    fn shown_items_sorted_best_first() {
        let items = shown_items(vec![
            row("1", 0.4, true),
            row("2", 0.9, true),
            row("3", 0.99, false),
            row("4", 0.4, true),
        ]);
        assert_eq!(
            items.iter().map(|i| i.job_id.as_str()).collect::<Vec<_>>(),
            ["2", "1", "4"]
        );
        assert_eq!(items[0].apply_url, "https://a.lt/apply/2");
        assert!(items[0].favourite);
        assert_eq!(items[1].apply_url, "https://a.lt/1", "falls back to the ad");
    }

    #[test]
    fn config_errors_have_a_code() {
        let dir = tempfile::tempdir().unwrap();
        assert!(
            load_config(dir.path()).unwrap().keywords.is_empty(),
            "no config.json → defaults"
        );
        std::fs::write(dir.path().join(CONFIG_FILE), "{broken").unwrap();
        assert_eq!(load_config(dir.path()).unwrap_err().code, "CONFIG_ERROR");
        std::fs::write(dir.path().join(CONFIG_FILE), r#"{"keywords": ["manager"]}"#).unwrap();
        assert_eq!(load_config(dir.path()).unwrap().keywords, ["manager"]);
    }
}
