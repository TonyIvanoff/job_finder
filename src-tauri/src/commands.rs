//! Tauri commands of the thin Mac slice (plan M3): `app_info`,
//! `get_scan_state`, `scan_start`, `get_results`. Errors reach the UI as
//! `{code, detail}` with stable codes.

use crate::state::{AppState, ScanGuard};
use jf_core::config::Config;
use jf_core::overrides::Overrides;
use jf_engine::lock::ScanLock;
use jf_engine::progress::{Progress, ProgressState, read_scan_state};
use jf_engine::report::write_run_reports;
use jf_engine::scan::{ScanEnv, ScanEvent, ScanOutcome, run_scan};
use jf_net::clamp::{RateSettings, clamp_rate};
use jf_net::clock::{Clock, SystemClock};
use jf_net::cooldown::CooldownStore;
use jf_net::events::{NetEvent, NetLog};
use jf_net::fetch::ReqwestFetcher;
use jf_net::limiter::{Limiter, RandomJitter};
use jf_net::retry::PoliteClient;
use jf_net::robots::RobotsChecker;
use jf_net::ssrf::SystemResolver;
use jf_platform::constants::{self, CONFIG_FILE, COOLDOWN_FILE, SCAN_LOCK_FILE, SCAN_STATE_FILE};
use jf_sources::portal::portal_sources;
use jf_sources::source::Source;
use jf_store::queries::ResultWithJob;
use serde::Serialize;
use std::path::Path;
use std::sync::{Arc, PoisonError};
use tauri::{AppHandle, Emitter, State};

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
}

/// Name, version, bundle id, OS and the `JOBFINDER_HOME` override (if any).
#[tauri::command]
pub fn app_info(app: AppHandle) -> AppInfo {
    AppInfo {
        name: constants::PRODUCT_NAME.to_string(),
        version: app.package_info().version.to_string(),
        identifier: constants::BUNDLE_ID.to_string(),
        os: std::env::consts::OS.to_string(),
        data_dir_override: std::env::var(constants::DATA_DIR_ENV).ok().filter(|v| !v.is_empty()),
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

/// The built-in sources, set up from the config.
fn sources(cfg: &Config) -> Vec<Box<dyn Source>> {
    jf_sources::sites::built_in(cfg)
}

/// Start a scan in the background. Progress arrives as [`EV_PROGRESS`]
/// events, the end as [`EV_FINISHED`].
#[tauri::command]
pub fn scan_start(app: AppHandle, state: State<'_, AppState>) -> Result<(), CmdError> {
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
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let progress = Arc::new(Progress::new(Arc::clone(&clock), Some(data_dir.join(SCAN_STATE_FILE))));
    let slot = Arc::clone(&state.progress);
    *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&progress));
    tauri::async_runtime::spawn(async move {
        let _guard = guard;
        let result = scan(&app, &cfg, &data_dir, &store, clock, &progress).await;
        if let Ok(out) = &result {
            // Best effort: the scan is saved either way.
            if let Err(e) = write_run_reports(&data_dir, &store, out.run_id, &cfg) {
                let _ = app.emit(EV_PROGRESS, ScanEvent::Log(format!("⚠ report: {}", e.code())));
            }
        }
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
        let _ = app.emit(EV_FINISHED, finished);
    });
    Ok(())
}

/// Build the polite client from the config and run one scan.
async fn scan(
    app: &AppHandle,
    cfg: &Config,
    data_dir: &Path,
    store: &std::sync::Mutex<jf_store::Store>,
    clock: Arc<dyn Clock>,
    progress: &Arc<Progress>,
) -> Result<ScanOutcome, CmdError> {
    let emit = |e: ScanEvent| {
        progress.on(&e);
        let _ = app.emit(EV_PROGRESS, e);
    };
    let clamped = clamp_rate(&RateSettings {
        interval_seconds: cfg.rate.interval_seconds,
        per_host: cfg.rate.per_host.clone(),
        jitter: cfg.rate.jitter,
        max_retries: cfg.rate.max_retries,
        cooldown_hours: cfg.rate.cooldown_hours,
        delay_seconds: cfg.delay_seconds,
    });
    let offset = *chrono::Local::now().offset();
    for w in &clamped.warnings {
        emit(ScanEvent::Log(w.line(offset)));
    }
    let fetcher = ReqwestFetcher::new().map_err(|e| CmdError::new(e.code(), e))?;
    let limiter = Arc::new(Limiter::new(clamped.limits, Arc::clone(&clock), Arc::new(RandomJitter)));
    let cooldowns = Arc::new(CooldownStore::load(data_dir.join(COOLDOWN_FILE), clock.wall()));
    let net_log: NetLog = {
        let net_app = app.clone();
        let net_progress = Arc::clone(progress);
        Arc::new(move |e: NetEvent| {
            let ev = ScanEvent::Log(e.line(offset));
            net_progress.on(&ev);
            let _ = net_app.emit(EV_PROGRESS, ev);
        })
    };
    let client = PoliteClient::new(
        Arc::new(fetcher),
        Arc::clone(&limiter),
        Arc::clone(&clock),
        clamped.policy,
    )
    .with_cooldowns(Arc::clone(&cooldowns))
    .with_log(Arc::clone(&net_log));
    // Own portals go through the SSRF-guarded fetcher; same limiter and
    // cooldowns, so per-host politeness holds across both clients.
    let portal_fetcher =
        ReqwestFetcher::for_portals(Arc::new(SystemResolver)).map_err(|e| CmdError::new(e.code(), e))?;
    let portal_client = Arc::new(
        PoliteClient::new(Arc::new(portal_fetcher), limiter, Arc::clone(&clock), clamped.policy)
            .with_cooldowns(cooldowns)
            .with_log(net_log),
    );
    let portal_robots = Arc::new(RobotsChecker::new(Arc::clone(&portal_client)));
    let mut sources = sources(cfg);
    sources.extend(portal_sources(&cfg.custom_sources, &portal_client, &portal_robots));
    let lock_path = data_dir.join(SCAN_LOCK_FILE);
    let env = ScanEnv {
        store,
        client: &client,
        clock: clock.as_ref(),
        sources: &sources,
        portal_client: Some(&portal_client),
        portal_robots: Some(&portal_robots),
        lock_path: &lock_path,
    };
    run_scan(cfg, env, &emit).await.map_err(|e| CmdError::new(e.code(), e))
}

/// A URL the UI may open: absolute `http`/`https` with a host, nothing else
/// (CLAUDE.md "Security": checked in Rust).
pub fn checked_url(url: &str) -> Result<tauri::Url, CmdError> {
    let u = tauri::Url::parse(url.trim()).map_err(|e| CmdError::new("BAD_URL", e))?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none_or(str::is_empty) {
        return Err(CmdError::new("BAD_URL", format!("not an http(s) URL: {url}")));
    }
    Ok(u)
}

/// Open something outside the app. Kinds: `url` (a job link, http/https
/// only). Data-folder targets (folder, latest report, config) come with
/// task 7.3.
#[tauri::command]
pub fn open_target(app: AppHandle, kind: String, url: Option<String>) -> Result<(), CmdError> {
    use tauri_plugin_opener::OpenerExt;
    match kind.as_str() {
        "url" => {
            let u = checked_url(url.as_deref().unwrap_or_default())?;
            app.opener()
                .open_url(u.as_str(), None::<&str>)
                .map_err(|e| CmdError::new("OPEN_FAILED", e))
        }
        other => Err(CmdError::new("BAD_TARGET", format!("unknown target kind: {other}"))),
    }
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

/// The shown rows as list items, best score first (ties: title).
pub fn shown_items(rows: Vec<ResultWithJob>) -> Vec<ResultItem> {
    let mut items: Vec<ResultItem> = rows
        .into_iter()
        .filter(|r| r.result.shown)
        .map(|r| ResultItem {
            job_id: r.result.job_id,
            title: r.job.title,
            company: r.job.company,
            url: r.job.url,
            site: r.job.site,
            details: r.job.details,
            score: r.result.score,
            fit: r.result.fit,
            sal_lo: r.result.sal_lo,
            sal_hi: r.result.sal_hi,
            sal_net: r.result.sal_net,
            is_new: r.result.is_new,
            region: r.result.region,
        })
        .collect();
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
    }

    #[test]
    fn only_http_urls_open() {
        assert_eq!(
            checked_url(" https://www.cvbankas.lt/x/1-2 ").unwrap().as_str(),
            "https://www.cvbankas.lt/x/1-2"
        );
        assert!(checked_url("http://remoteok.com/remote-jobs/a").is_ok());
        for bad in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "mailto:a@b.lt",
            "/relative",
            "",
            "https://",
        ] {
            assert_eq!(checked_url(bad).unwrap_err().code, "BAD_URL", "{bad}");
        }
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
