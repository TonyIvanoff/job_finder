//! Runs, schedule and data commands (plan 8.2): summary, history,
//! re-score, daily schedule, export of the current view, delete all data.

use crate::commands::{CmdError, EV_FINISHED, EV_PROGRESS, Finished, ResultItem, item_of, shown_items};
use crate::state::{AppState, ScanGuard};
use jf_core::overrides::Overrides;
use jf_engine::lock::ScanLock;
use jf_engine::report::{csv_report, lang_code, write_run_reports};
use jf_engine::rescore::rescore;
use jf_engine::scan::ScanEvent;
use jf_net::clock::SystemClock;
use jf_platform::constants::{CONFIG_FILE, DB_FILE, REPORTS_DIR, SCAN_LOCK_FILE};
use jf_platform::data_dir::Os;
use jf_platform::reset::{ResetHooks, reset_all as reset_core, webview_dirs};
use jf_platform::scheduler::{DailyTime, Target, install_steps, installed, remove_steps, run_steps};
use jf_store::Store;
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};
use tauri::{AppHandle, Emitter, Manager, State};

/// A database error as a command error.
fn db(e: jf_store::StoreError) -> CmdError {
    CmdError::new(e.code(), e)
}

/// One run for the Scans tab.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct RunView {
    /// Id.
    #[ts(type = "number")]
    pub id: i64,
    /// Start.
    pub started: String,
    /// End.
    pub finished: Option<String>,
    /// `lt,eu` or `rescore`.
    pub regions: String,
    /// `running` / `done` / `interrupted`.
    pub status: String,
    /// Run stats (spec §5).
    #[ts(type = "Record<string, number> | null")]
    pub stats: Option<Value>,
}

/// One chart bar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct ChartBar {
    /// Run id.
    #[ts(type = "number")]
    pub run_id: i64,
    /// Start.
    pub started: String,
    /// Shown.
    #[ts(type = "number")]
    pub shown: i64,
    /// New.
    #[ts(type = "number")]
    pub new: i64,
}

/// Header, cards, Scans and Sources tabs.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct SummaryView {
    /// Last 30 runs, newest first.
    pub runs: Vec<RunView>,
    /// Newest completed run.
    #[ts(type = "number | null")]
    pub latest_run: Option<i64>,
    /// Jobs in the database.
    #[ts(type = "number")]
    pub jobs_total: i64,
    /// Distinct jobs ever shown.
    #[ts(type = "number")]
    pub matched_total: i64,
    /// Completed scans.
    #[ts(type = "number")]
    pub runs_total: i64,
    /// Jobs marked favourite.
    #[ts(type = "number")]
    pub favourites: i64,
    /// Jobs marked applied.
    #[ts(type = "number")]
    pub applied: i64,
    /// Jobs marked rejected.
    #[ts(type = "number")]
    pub rejected: i64,
    /// Jobs in the archive.
    #[ts(type = "number")]
    pub archived: i64,
    /// Per-source status of the newest completed run.
    #[ts(type = "Array<Record<string, unknown>>")]
    pub sources: Value,
    /// Last 20 completed runs, oldest first.
    pub chart: Vec<ChartBar>,
    /// Sources that found nothing in each of the last [`ZERO_RUNS`] completed
    /// scans (spec §16 warning).
    pub zero_sources: Vec<String>,
}

/// Completed scans in a row with 0 results before a source gets a warning.
pub const ZERO_RUNS: usize = 3;

/// Sources with `found == 0` in each of the newest [`ZERO_RUNS`] completed
/// scans (re-scores have no source status and are skipped). `runs` is
/// newest first, as the summary lists them.
pub fn zero_sources(runs: &[jf_store::queries::RunInfo]) -> Vec<String> {
    /// Source key → found, from one run's status list.
    fn found(json: &str) -> Option<Vec<(String, u64)>> {
        let list: Vec<Value> = serde_json::from_str(json).ok()?;
        Some(
            list.iter()
                .filter_map(|s| Some((s.get("source")?.as_str()?.to_string(), s.get("found")?.as_u64()?)))
                .collect(),
        )
    }
    let last: Vec<Vec<(String, u64)>> = runs
        .iter()
        .filter(|r| r.status == "done" && r.regions != "rescore")
        .filter_map(|r| r.sources_json.as_deref().and_then(found))
        .take(ZERO_RUNS)
        .collect();
    if last.len() < ZERO_RUNS {
        return Vec::new();
    }
    let zero_in = |run: &Vec<(String, u64)>, key: &str| run.iter().any(|(k, n)| k == key && *n == 0);
    let mut out: Vec<String> = last[0]
        .iter()
        .filter(|(k, _)| last.iter().all(|run| zero_in(run, k)))
        .map(|(k, _)| k.clone())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The summary.
#[tauri::command]
pub fn get_summary(state: State<'_, AppState>) -> Result<SummaryView, CmdError> {
    let store = state.store.lock().unwrap_or_else(PoisonError::into_inner);
    let s = store.summary().map_err(db)?;
    let chart = store.chart().map_err(db)?;
    let parse = |t: Option<&str>| t.and_then(|t| serde_json::from_str::<Value>(t).ok());
    Ok(SummaryView {
        runs: s
            .runs
            .iter()
            .map(|r| RunView {
                id: r.id,
                started: r.started.clone(),
                finished: r.finished.clone(),
                regions: r.regions.clone(),
                status: r.status.clone(),
                stats: parse(r.stats_json.as_deref()),
            })
            .collect(),
        latest_run: s.latest_run,
        jobs_total: s.totals.jobs_total,
        matched_total: s.totals.matched_total,
        runs_total: s.totals.runs_total,
        favourites: s.totals.favourites,
        applied: s.totals.applied,
        rejected: s.totals.rejected,
        archived: s.totals.archived,
        sources: parse(s.latest_sources_json.as_deref()).unwrap_or(Value::Array(Vec::new())),
        chart: chart
            .into_iter()
            .map(|c| ChartBar {
                run_id: c.run_id,
                started: c.started,
                shown: c.shown,
                new: c.new,
            })
            .collect(),
        zero_sources: zero_sources(&s.runs),
    })
}

/// One History row.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct HistoryItem {
    /// The latest shown result.
    pub item: ResultItem,
    /// Runs it was shown in.
    #[ts(type = "number")]
    pub times_matched: i64,
    /// Collected by the newest completed run.
    pub in_latest: bool,
    /// First seen.
    pub first_seen: String,
    /// The scan that first showed it (its History group).
    #[ts(type = "number")]
    pub first_run: i64,
    /// When that scan started.
    pub first_run_started: String,
}

/// History-shaped store rows as list items.
pub fn history_items(rows: Vec<jf_store::queries::HistoryRow>) -> Vec<HistoryItem> {
    rows.into_iter()
        .map(|h| HistoryItem {
            first_seen: h.latest.job.first_seen.clone(),
            item: item_of(h.latest),
            times_matched: h.times_matched,
            in_latest: h.in_latest,
            first_run: h.first_run,
            first_run_started: h.first_run_started,
        })
        .collect()
}

/// Every job ever shown and not archived, grouped by the scan that first
/// showed it (newest first), best score first within a scan.
#[tauri::command]
pub fn get_history(state: State<'_, AppState>) -> Result<Vec<HistoryItem>, CmdError> {
    let store = state.store.lock().unwrap_or_else(PoisonError::into_inner);
    Ok(history_items(store.history().map_err(db)?))
}

/// Re-score the last scan with the current settings, in the background
/// (spec §5). Ends with [`EV_FINISHED`] like a scan.
#[tauri::command]
pub fn rescore_start(app: AppHandle, state: State<'_, AppState>) -> Result<(), CmdError> {
    let cfg = Overrides::load(&state.data_dir.join(CONFIG_FILE))
        .and_then(|o| o.config())
        .map_err(|e| CmdError::new("CONFIG_ERROR", e))?;
    let guard = ScanGuard::try_start(&state.scanning)
        .ok_or_else(|| CmdError::new("SCAN_RUNNING", "a scan is already running"))?;
    let (data_dir, store, log) = (state.data_dir.clone(), Arc::clone(&state.store), state.log.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        let on = |e: ScanEvent| {
            if let ScanEvent::Log(l) = &e {
                log.scan(l);
            }
            let _ = app.emit(EV_PROGRESS, e);
        };
        let result = rescore(&cfg, &store, &SystemClock, &data_dir.join(SCAN_LOCK_FILE), &on);
        let finished = match result {
            Ok(out) => {
                if let Err(e) = write_run_reports(&data_dir, &store, out.run_id, &cfg) {
                    on(ScanEvent::Log(format!("⚠ report: {}", e.code())));
                }
                Finished {
                    run_id: Some(out.run_id),
                    shown: out.stats.shown,
                    new: out.stats.new,
                    error: None,
                }
            }
            Err(e) => Finished {
                run_id: None,
                shown: 0,
                new: 0,
                error: Some(CmdError::new(e.code(), e)),
            },
        };
        let _ = app.emit(EV_FINISHED, finished);
    });
    Ok(())
}

/// The daily schedule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct ScheduleView {
    /// Registered.
    pub enabled: bool,
    /// `HH:MM`, when registered.
    pub time: Option<String>,
}

/// This machine's scheduler target.
fn target() -> Result<Target, CmdError> {
    crate::schedule::target().ok_or_else(|| CmdError::new("SCHEDULE_ERROR", "no home folder or executable path"))
}

/// The view of what is installed.
fn schedule_view(t: &Target) -> ScheduleView {
    let i = installed(t);
    ScheduleView {
        enabled: i.is_some(),
        time: i.map(|i| i.at.to_string()),
    }
}

/// The daily schedule as the OS has it.
#[tauri::command]
pub fn schedule_get() -> Result<ScheduleView, CmdError> {
    Ok(schedule_view(&target()?))
}

/// Turn the daily scan on at `time` (HH:MM) or off.
#[tauri::command]
pub fn schedule_set(enabled: bool, time: Option<String>) -> Result<ScheduleView, CmdError> {
    let t = target()?;
    let steps = if enabled {
        let at = time
            .as_deref()
            .and_then(DailyTime::parse)
            .ok_or_else(|| CmdError::new("BAD_TIME", "time must be HH:MM"))?;
        install_steps(&t, at)
    } else {
        remove_steps(&t)
    };
    run_steps(&steps).map_err(|e| CmdError::new(e.code(), e))?;
    Ok(schedule_view(&t))
}

/// Write the shown results of a run as CSV or JSON to `reports/`; returns
/// the file path.
pub fn export_to(data_dir: &Path, store: &Store, run_id: i64, format: &str) -> Result<PathBuf, CmdError> {
    let rows = store.run_results(run_id).map_err(db)?;
    let (ext, text) = match format {
        "csv" => ("csv", csv_report(&rows)),
        "json" => (
            "json",
            serde_json::to_string_pretty(&shown_items(rows)).map_err(|e| CmdError::new("EXPORT_ERROR", e))?,
        ),
        other => return Err(CmdError::new("BAD_FORMAT", other)),
    };
    let dir = data_dir.join(REPORTS_DIR);
    std::fs::create_dir_all(&dir).map_err(|e| CmdError::new("EXPORT_ERROR", e))?;
    let path = dir.join(format!("export_run{run_id}.{ext}"));
    std::fs::write(&path, text).map_err(|e| CmdError::new("EXPORT_ERROR", e))?;
    Ok(path)
}

/// Export the Results view (default: the latest completed run).
#[tauri::command]
pub fn export_view(state: State<'_, AppState>, format: String, run_id: Option<i64>) -> Result<String, CmdError> {
    let store = state.store.lock().unwrap_or_else(PoisonError::into_inner);
    let run_id = match run_id {
        Some(id) => id,
        None => store
            .latest_done_run()
            .map_err(db)?
            .ok_or_else(|| CmdError::new("NO_SCAN_YET", "no completed scan"))?,
    };
    Ok(export_to(&state.data_dir, &store, run_id, &format)?
        .to_string_lossy()
        .into_owned())
}

/// What reset left.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
pub struct ResetView {
    /// Everything deleted and verified.
    pub clean: bool,
    /// Paths that remain.
    pub remaining: Vec<String>,
    /// The schedule is still registered.
    pub schedule_left: bool,
    /// Errors met on the way.
    pub errors: Vec<String>,
}

/// The app's live parts for reset.
struct Hooks<'a> {
    /// App state.
    state: &'a AppState,
    /// Scheduler target.
    target: Option<Target>,
}

impl ResetHooks for Hooks<'_> {
    fn scanning(&self) -> bool {
        self.state.is_scanning() || ScanLock::is_held(&self.state.data_dir.join(SCAN_LOCK_FILE))
    }
    fn remove_schedule(&mut self) -> Result<(), String> {
        match &self.target {
            Some(t) => run_steps(&remove_steps(t)).map_err(|e| e.to_string()),
            None => Ok(()),
        }
    }
    fn schedule_installed(&self) -> bool {
        self.target.as_ref().is_some_and(|t| installed(t).is_some())
    }
    fn close_logging(&mut self) {
        self.state.log.close();
    }
    fn close_database(&mut self) {
        if let Ok(mem) = Store::open(Path::new(":memory:")) {
            *self.state.store.lock().unwrap_or_else(PoisonError::into_inner) = mem;
        }
    }
    fn clear_memory(&mut self) {
        *self.state.progress.lock().unwrap_or_else(PoisonError::into_inner) = None;
        *self.state.tested_portal.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Delete all data (spec §13). `confirm_word` must be the localised word.
/// Afterwards the database and logs start fresh in the empty folder.
#[tauri::command]
pub fn reset_all(app: AppHandle, state: State<'_, AppState>, confirm_word: String) -> Result<ResetView, CmdError> {
    let lang = Overrides::load(&state.data_dir.join(CONFIG_FILE))
        .and_then(|o| o.config())
        .map(|c| lang_code(&c))
        .unwrap_or("en");
    let word = jf_engine::i18n::t(lang, "reset.confirm_word", &[]);
    let os = Os::current();
    let home_key = if os == Os::Windows { "USERPROFILE" } else { "HOME" };
    let outside = std::env::var_os(home_key)
        .map(PathBuf::from)
        .map(|home| webview_dirs(os, &home, &|k| std::env::var(k).ok()))
        .unwrap_or_default();
    // Clear what the live web view holds before deleting its folders.
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.clear_all_browsing_data();
    }
    let mut hooks = Hooks {
        state: &state,
        target: crate::schedule::target(),
    };
    let report = reset_core(&state.data_dir, &outside, &mut hooks, &confirm_word, &word)
        .map_err(|e| CmdError::new(e.code(), e))?;
    if let Ok(store) = Store::open(&state.data_dir.join(DB_FILE)) {
        *state.store.lock().unwrap_or_else(PoisonError::into_inner) = store;
    }
    state.log.reopen(&state.data_dir);
    state.log.app("all data deleted");
    Ok(ResetView {
        clean: report.clean(),
        remaining: report
            .remaining
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
        schedule_left: report.schedule_left,
        errors: report.errors,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn export_formats() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join(DB_FILE)).unwrap();
        let p = export_to(dir.path(), &store, 1, "csv").unwrap();
        assert!(p.ends_with("reports/export_run1.csv"));
        assert!(std::fs::read_to_string(&p).unwrap().starts_with("\u{feff}shown,score"));
        let j = export_to(dir.path(), &store, 1, "json").unwrap();
        assert_eq!(std::fs::read_to_string(j).unwrap(), "[]");
        assert_eq!(export_to(dir.path(), &store, 1, "xml").unwrap_err().code, "BAD_FORMAT");
    }

    /// A finished run with a source status JSON.
    fn run(id: i64, regions: &str, sources: &str) -> jf_store::queries::RunInfo {
        jf_store::queries::RunInfo {
            id,
            started: String::new(),
            finished: None,
            regions: regions.into(),
            status: "done".into(),
            stats_json: None,
            sources_json: Some(sources.into()),
        }
    }

    #[test]
    fn zero_sources_needs_three_scans_in_a_row() {
        let zero = r#"[{"source":"wwr","found":0},{"source":"jobicy","found":0}]"#;
        let some = r#"[{"source":"wwr","found":0},{"source":"jobicy","found":3}]"#;
        // Newest first; the re-score in between is skipped.
        let runs = vec![
            run(5, "lt,eu", zero),
            run(4, "rescore", "[]"),
            run(3, "lt,eu", zero),
            run(2, "eu", zero),
        ];
        assert_eq!(zero_sources(&runs), vec!["jobicy".to_string(), "wwr".to_string()]);
        let runs = vec![run(5, "lt,eu", zero), run(3, "lt,eu", some), run(2, "eu", zero)];
        assert_eq!(zero_sources(&runs), vec!["wwr".to_string()]);
        assert!(zero_sources(&runs[..2]).is_empty());
        let mut interrupted = run(6, "lt,eu", zero);
        interrupted.status = "interrupted".into();
        assert_eq!(
            zero_sources(&[interrupted, run(3, "lt", some), run(2, "lt", some), run(1, "lt", some)]),
            vec!["wwr".to_string()]
        );
    }

    #[test]
    fn analysis_view_reads_stored_json() {
        let a = crate::commands::analysis_view(
            r#"{"matched":{"backend":["rust"]},"missing":["frontend"],"flags":["below your level"],"custom":["sql"],"role":0.5,"skills":1.0,"lang":1.0,"sen":0.25}"#,
        );
        assert_eq!(a.matched["backend"], vec!["rust".to_string()]);
        assert_eq!((a.missing.len(), a.flags.len(), a.custom.len(), a.sen), (1, 1, 1, 0.25));
        assert_eq!(
            crate::commands::analysis_view("{}"),
            crate::commands::AnalysisView::default()
        );
        assert_eq!(
            crate::commands::analysis_view("garbage"),
            crate::commands::AnalysisView::default()
        );
    }
}
