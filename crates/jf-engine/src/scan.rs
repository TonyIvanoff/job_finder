//! The scan pipeline (spec §5): pre-check → lock → run row → ① collect
//! (LT queries on LT sites, English twins on EU boards + LinkedIn, D34) →
//! stop words → cached descriptions → ② detail pages within the caps →
//! ③ evaluate → save jobs, results and the finished run in one transaction.

use crate::lock::{LockError, ScanLock};
use chrono::{DateTime, Duration, Local, Utc};
use jf_core::config::{Config, Region, Site};
use jf_core::evaluate::{EvaluatedJob, PoolJob, evaluate};
use jf_core::fit::{Analysis, quick_title_score};
use jf_core::job::JobText;
use jf_core::salary::RawSalary;
use jf_core::text::has_term;
use jf_net::clock::Clock;
use jf_net::retry::{PoliteClient, PoliteError};
use jf_net::robots::RobotsChecker;
use jf_sources::detail::{detail_url, needs_detail, parse_detail};
use jf_sources::job::{Job, age_days};
use jf_sources::source::{CollectCtx, Source, SourceStatus};
use jf_store::jobs::JobRow;
use jf_store::results::ResultRow;
use jf_store::runs::{RunSave, RunStatus};
use jf_store::time::to_iso;
use jf_store::{Store, StoreError};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

/// Why a scan did not run or could not be saved.
#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    /// No search queries (spec §5 step 1).
    #[error("no search queries: upload a CV or set queries in Settings")]
    NoKeywords,
    /// Another scan holds the lock.
    #[error("a scan is already running")]
    ScanRunning,
    /// The lock file failed.
    #[error(transparent)]
    Lock(LockError),
    /// Re-score needs a completed scan first.
    #[error("there is no completed scan to re-score")]
    NoScanYet,
    /// The database failed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl ScanError {
    /// Stable error code for the UI.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoKeywords => "NO_KEYWORDS",
            Self::ScanRunning => "SCAN_RUNNING",
            Self::Lock(_) => "LOCK_ERROR",
            Self::NoScanYet => "NO_SCAN_YET",
            Self::Store(e) => e.code(),
        }
    }
}

/// The scan phases shown in progress (spec §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Phase {
    /// ① Collect listings.
    Collect,
    /// ② Open full descriptions.
    Details,
    /// ③ Analyse.
    Analyse,
    /// Saving.
    Save,
}

/// Progress reported while scanning; serialised for the UI as
/// `{"kind": "log", "value": "…"}` etc.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
#[ts(export)]
pub enum ScanEvent {
    /// A new run row exists.
    Started {
        /// Its id.
        #[ts(type = "number")]
        run_id: i64,
    },
    /// A phase began.
    Phase(Phase),
    /// A live log line.
    Log(String),
}

/// Run stats (spec §5 "Run stats").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, serde::Deserialize)]
#[serde(default)]
pub struct RunStats {
    /// Jobs collected from all sources.
    pub raw: usize,
    /// Left after the stop words and the age limit.
    pub after_exclude: usize,
    /// Skipped as posted more than `max_age_days` ago (not opened, analysed
    /// or stored).
    #[serde(default)]
    pub cut_age: usize,
    /// Analysed with a full description.
    pub analyzed_full: usize,
    /// Hidden as not open to Lithuania.
    pub cut_geo: usize,
    /// Hidden by the salary filter.
    pub cut_salary: usize,
    /// Hidden below the thresholds.
    pub cut_score: usize,
    /// Shown.
    pub shown: usize,
    /// Shown and never seen before.
    pub new: usize,
    /// Shown and first seen within the "New" window.
    pub recent: usize,
    /// For a re-score: the scan whose jobs were re-scored.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rescore_of: Option<i64>,
}

/// A finished scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanOutcome {
    /// The run id.
    pub run_id: i64,
    /// Its stats.
    pub stats: RunStats,
    /// Per-source status.
    pub sources: Vec<SourceStatus>,
}

/// What a scan works with.
pub struct ScanEnv<'a> {
    /// The database, shared with the app: locked only briefly (start and
    /// save), never across a network wait.
    pub store: &'a Mutex<Store>,
    /// The polite client (with the cooldown store attached).
    pub client: &'a PoliteClient,
    /// Time source.
    pub clock: &'a dyn Clock,
    /// Available sources; the config picks which run.
    pub sources: &'a [Box<dyn Source>],
    /// Client over the SSRF-guarded fetcher for own portals' detail pages
    /// (none → portal jobs get no detail page).
    pub portal_client: Option<&'a PoliteClient>,
    /// robots.txt checker for own portals' detail pages.
    pub portal_robots: Option<&'a RobotsChecker>,
    /// `scan.lock` in the data folder.
    pub lock_path: &'a Path,
}

impl std::fmt::Debug for ScanEnv<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScanEnv")
            .field("lock_path", &self.lock_path)
            .finish_non_exhaustive()
    }
}

/// Run `f` with the database locked (a poisoned lock still holds a valid
/// connection).
pub(crate) fn db<T>(
    store: &Mutex<Store>,
    f: impl FnOnce(&mut Store) -> Result<T, StoreError>,
) -> Result<T, StoreError> {
    f(&mut store.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Stored timestamp for a wall-clock instant (local time, spec §2.3).
pub(crate) fn stamp(t: DateTime<Utc>) -> String {
    to_iso(t.with_timezone(&Local).naive_local())
}

/// The stored region name.
pub(crate) fn region_str(r: Region) -> &'static str {
    match r {
        Region::Lt => "lt",
        Region::Eu => "eu",
    }
}

/// Whether a stop word hits the job's title, company, details or URL (spec §5
/// step 4).
pub fn excluded(job: &Job, exclude: &[String]) -> bool {
    if exclude.is_empty() {
        return false;
    }
    let text = format!("{} {} {} {}", job.title, job.company, job.details, job.url);
    exclude.iter().any(|t| !t.trim().is_empty() && has_term(t, &text))
}

/// The stored analysis JSON (spec §2.3 `results.analysis`).
pub fn analysis_json(a: &Analysis) -> String {
    serde_json::json!({
        "matched": a.matched,
        "missing": a.missing,
        "flags": a.flags.iter().map(|f| f.text()).collect::<Vec<_>>(),
        "custom": a.custom_hits,
        "role": a.role,
        "skills": a.skills,
        "lang": a.language,
        "sen": a.seniority,
    })
    .to_string()
}

/// The sources the config selects: selected region, and for built-in
/// sources an enabled site (portal sources are built only when enabled).
fn selected<'s>(cfg: &Config, sources: &'s [Box<dyn Source>]) -> Vec<&'s dyn Source> {
    sources
        .iter()
        .map(AsRef::as_ref)
        .filter(|s| {
            let built_in = Site::ALL.iter().any(|site| site.key() == s.key());
            cfg.regions.contains(&s.region()) && (!built_in || cfg.sites.iter().any(|site| site.key() == s.key()))
        })
        .collect()
}

/// The search keywords for English-language sources (D34): each Lithuanian
/// query replaced by its English twin, duplicates dropped.
pub fn english_keywords(keywords: &[String], twins: &BTreeMap<String, String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for k in keywords {
        let q = twins.get(k).map_or(k.as_str(), |t| t.trim());
        if !q.is_empty() && !out.iter().any(|x| x == q) {
            out.push(q.to_string());
        }
    }
    out
}

/// Whether a source searches with the English twins: EU boards and both
/// LinkedIn searches (D34).
fn uses_english(src: &dyn Source) -> bool {
    src.region() == Region::Eu || src.key() == jf_sources::sites::linkedin::KEY
}

/// Whether a job was posted more than `max_days` days before `today`
/// (`max_days` 0 = no limit; a job without a known age is kept).
pub fn too_old(job: &Job, max_days: u32, today: chrono::NaiveDate) -> bool {
    max_days > 0 && age_days(job, today).is_some_and(|d| d > i64::from(max_days))
}

/// Choose detail pages (spec §5 step 6, §4 caps): jobs without a
/// description and a quick title score > 0, highest first, within
/// `max_details` and the per-site caps. Returns the chosen pool indices and
/// the number left over ("queued") per site.
pub fn pick_details(pool: &[(Job, Region)], cfg: &Config) -> (Vec<usize>, HashMap<String, usize>) {
    let mut scored: Vec<(u32, usize)> = pool
        .iter()
        .enumerate()
        .filter(|(_, (j, _))| needs_detail(j))
        .filter_map(|(i, (j, _))| {
            let text = JobText {
                title: &j.title,
                company: &j.company,
                details: &j.details,
                description: "",
                url: &j.url,
            };
            let score = quick_title_score(&text, cfg);
            (score > 0).then_some((score, i))
        })
        .collect();
    scored.sort_by_key(|(score, i)| (std::cmp::Reverse(*score), *i));
    let mut picked = Vec::new();
    let mut per_site: HashMap<&str, u32> = HashMap::new();
    let mut queued: HashMap<String, usize> = HashMap::new();
    for (_, i) in scored {
        let site = pool[i].0.site.as_str();
        let used = per_site.entry(site).or_default();
        let cap = cfg.max_details_per_site.get(site).copied().unwrap_or(u32::MAX);
        if picked.len() < cfg.max_details as usize && *used < cap {
            *used += 1;
            picked.push(i);
        } else {
            *queued.entry(site.to_string()).or_default() += 1;
        }
    }
    (picked, queued)
}

/// Detail pages fetched for one site.
struct SiteDetails {
    /// Source key.
    site: String,
    /// Pool index → parsed detail.
    details: Vec<(usize, jf_sources::detail::Detail)>,
    /// Requests made.
    requests: usize,
    /// Picked but not fetched (site paused or no portal client).
    left: usize,
    /// Last error.
    error: Option<String>,
}

/// Fetch the picked detail pages: sites in parallel, one site's pages in
/// order (the limiter keeps each host polite). Own portals go through the
/// portal client and robots.txt; a cooldown stops that site.
async fn fetch_details(
    env: &ScanEnv<'_>,
    pool: &[(Job, Region)],
    picked: &[usize],
    log: &(dyn Fn(String) + Send + Sync),
) -> Vec<SiteDetails> {
    let mut by_site: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for &i in picked {
        by_site.entry(pool[i].0.site.as_str()).or_default().push(i);
    }
    let work = by_site.into_iter().map(|(site, idxs)| async move {
        let portal = site.starts_with("custom_");
        let mut out = SiteDetails {
            site: site.to_string(),
            details: Vec::new(),
            requests: 0,
            left: 0,
            error: None,
        };
        let client = if portal { env.portal_client } else { Some(env.client) };
        let Some(client) = client else {
            out.left = idxs.len();
            return out;
        };
        for (n, &i) in idxs.iter().enumerate() {
            let job = &pool[i].0;
            let url = detail_url(job);
            if portal {
                match env.portal_robots.map(|r| r.allowed(&url)) {
                    Some(fut) => match fut.await {
                        Ok(true) => {}
                        Ok(false) => continue,
                        Err(PoliteError::Cooldown { .. } | PoliteError::Paused { .. }) => {
                            out.left = idxs.len() - n;
                            break;
                        }
                        Err(e) => {
                            out.error = Some(e.to_string());
                            continue;
                        }
                    },
                    None => continue,
                }
            }
            out.requests += 1;
            match client.get(&url).await {
                Ok(resp) if resp.is_success() => {
                    log(format!("📄 {site} {}", job.title));
                    if let Some(d) = parse_detail(site, &url, &resp.body) {
                        out.details.push((i, d));
                    }
                }
                Ok(resp) => out.error = Some(format!("HTTP {} for {url}", resp.status)),
                Err(PoliteError::Cooldown { .. } | PoliteError::Paused { .. }) => {
                    out.left = idxs.len() - n;
                    break;
                }
                Err(e) => out.error = Some(e.to_string()),
            }
        }
        out
    });
    futures_util::future::join_all(work).await
}

/// Take the scan lock (another scan or re-score → `SCAN_RUNNING`).
pub(crate) fn acquire(path: &Path) -> Result<ScanLock, ScanError> {
    ScanLock::try_acquire(path).map_err(|e| match e {
        LockError::Busy => ScanError::ScanRunning,
        other => ScanError::Lock(other),
    })
}

/// Run a scan.
pub async fn run_scan(
    cfg: &Config,
    env: ScanEnv<'_>,
    on: &(dyn Fn(ScanEvent) + Send + Sync),
) -> Result<ScanOutcome, ScanError> {
    if cfg.keywords.iter().all(|k| k.trim().is_empty()) {
        return Err(ScanError::NoKeywords);
    }
    let _lock = acquire(env.lock_path)?;

    let started = env.clock.wall();
    let now = stamp(started);
    let window_start = stamp(started - Duration::hours(i64::from(cfg.new_window_hours)));
    let regions: Vec<&str> = cfg.regions.iter().map(|r| region_str(*r)).collect();
    let today = started.with_timezone(&Local).date_naive();
    let run_id = db(env.store, |s| s.create_run(&now, &regions.join(",")))?;
    on(ScanEvent::Started { run_id });
    let (seen, cached) = db(env.store, |s| Ok((s.known_jobs()?, s.cached_details()?)))?;
    let known: HashSet<String> = seen.keys().cloned().collect();

    // ① Collect, all selected sources in parallel (the limiter serialises
    // each host).
    on(ScanEvent::Phase(Phase::Collect));
    let keywords: Vec<String> = cfg
        .keywords
        .iter()
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
        .collect();
    let english = english_keywords(&keywords, &cfg.keyword_twins);
    let log = |line: String| on(ScanEvent::Log(line));
    let ctx = CollectCtx {
        client: env.client,
        keywords: &keywords,
        pages_per_keyword: cfg.pages_per_keyword,
        stop_when_only_known: cfg.stop_paging_when_no_new,
        known: &known,
        log: &log,
    };
    let ctx_en = CollectCtx {
        keywords: &english,
        ..ctx
    };
    let chosen = selected(cfg, env.sources);
    let collected = futures_util::future::join_all(
        chosen
            .iter()
            .map(|s| s.collect(if uses_english(*s) { &ctx_en } else { &ctx })),
    )
    .await;

    let mut stats = RunStats::default();
    let mut sources = Vec::new();
    let mut pool: Vec<(Job, Region)> = Vec::new();
    let mut ids = HashSet::new();
    for (src, c) in chosen.iter().zip(collected) {
        stats.raw += c.jobs.len();
        for mut job in c.jobs {
            if excluded(&job, &cfg.exclude) || !ids.insert(job.id.clone()) {
                continue;
            }
            if too_old(&job, cfg.max_age_days, today) {
                stats.cut_age += 1;
                continue;
            }
            // Reuse a cached description (spec §5 step 5).
            if job.description.is_none()
                && let Some(d) = cached.get(&job.id)
            {
                job.description = Some(d.description.clone());
                if job.salary.is_none() {
                    job.salary = d
                        .salary_json
                        .as_deref()
                        .and_then(|s| serde_json::from_str::<RawSalary>(s).ok());
                }
            }
            pool.push((job, src.region()));
        }
        sources.push(c.status);
    }
    stats.after_exclude = pool.len();
    if stats.cut_age > 0 {
        log(format!(
            "⏭ skipped {} job ads older than {} days",
            stats.cut_age, cfg.max_age_days
        ));
    }

    // ② Detail pages for the most promising jobs without a description.
    let (picked, mut queued) = pick_details(&pool, cfg);
    if !picked.is_empty() {
        on(ScanEvent::Phase(Phase::Details));
        let fetched = fetch_details(&env, &pool, &picked, &log).await;
        for site in fetched {
            for (idx, detail) in site.details {
                let job = &mut pool[idx].0;
                job.description = Some(detail.description);
                if job.salary.is_none() {
                    job.salary = detail.salary;
                }
                if job.apply_url.is_none() {
                    job.apply_url = detail.apply_url;
                }
            }
            *queued.entry(site.site.clone()).or_default() += site.left;
            if let Some(st) = sources.iter_mut().find(|st| st.source == site.site) {
                st.requests += site.requests;
                if let Some(e) = site.error {
                    st.error(&e);
                }
            }
        }
    }
    for st in &mut sources {
        st.queued = queued.get(&st.source).copied().unwrap_or(0);
    }
    stats.analyzed_full = pool.iter().filter(|(j, _)| j.description.is_some()).count();

    // ③ Analyse.
    on(ScanEvent::Phase(Phase::Analyse));
    let pool_jobs: Vec<PoolJob<'_>> = pool
        .iter()
        .map(|(j, region)| PoolJob {
            id: &j.id,
            region: *region,
            geo: &j.geo,
            text: JobText {
                title: &j.title,
                company: &j.company,
                details: &j.details,
                description: j.description.as_deref().unwrap_or(""),
                url: &j.url,
            },
            salary: j.salary.as_ref(),
        })
        .collect();
    let eval = evaluate(&pool_jobs, cfg, &seen, &now, &window_start);
    stats.cut_geo = eval.stats.cut_geo;
    stats.cut_salary = eval.stats.cut_salary;
    stats.cut_score = eval.stats.cut_score;
    stats.shown = eval.stats.shown;
    stats.new = eval.stats.new;
    stats.recent = eval.stats.recent;

    // Save everything in one transaction.
    on(ScanEvent::Phase(Phase::Save));
    let salary_json: Vec<Option<String>> = pool.iter().map(|(j, _)| j.salary_json()).collect();
    let drops: Vec<Option<String>> = eval.jobs.iter().map(|e| e.drop.as_ref().map(|d| d.text())).collect();
    let analyses: Vec<String> = eval.jobs.iter().map(|e| analysis_json(&e.analysis)).collect();
    let job_rows: Vec<JobRow<'_>> = pool
        .iter()
        .zip(&salary_json)
        .map(|((j, _), sal)| JobRow {
            id: &j.id,
            site: &j.site,
            url: &j.url,
            title: &j.title,
            company: &j.company,
            details: &j.details,
            description: j.description.as_deref(),
            salary_json: sal.as_deref(),
            apply_url: j.apply_url.as_deref(),
        })
        .collect();
    let result_rows: Vec<ResultRow<'_>> = pool
        .iter()
        .zip(&eval.jobs)
        .zip(drops.iter().zip(&analyses))
        .map(|(((j, region), e), (drop, analysis))| result_row(j, *region, e, drop.as_deref(), analysis))
        .collect();
    let stats_json = serde_json::to_string(&stats).unwrap_or_else(|_| "{}".into());
    let sources_json = serde_json::to_string(&sources).unwrap_or_else(|_| "[]".into());
    let finished = stamp(env.clock.wall());
    let save = RunSave {
        run_id,
        finished: &finished,
        jobs: &job_rows,
        results: &result_rows,
        stats_json: &stats_json,
        sources_json: &sources_json,
    };
    if let Err(e) = db(env.store, |s| s.save_run(&save)) {
        // Best effort: keep the run from looking as if it is still going.
        let _ = db(env.store, |s| {
            s.finish_run(run_id, &finished, RunStatus::Interrupted, &stats_json, &sources_json)
        });
        return Err(e.into());
    }
    if let Some(c) = env.client.cooldowns() {
        let _ = c.save();
    }
    Ok(ScanOutcome { run_id, stats, sources })
}

/// One result row.
pub(crate) fn result_row<'a>(
    job: &'a Job,
    region: Region,
    e: &EvaluatedJob<String>,
    drop: Option<&'a str>,
    analysis: &'a str,
) -> ResultRow<'a> {
    ResultRow {
        job_id: &job.id,
        score: e.score.unwrap_or(0.0),
        fit: e.analysis.fit,
        sal_lo: e.salary.map(|s| s.lo),
        sal_hi: e.salary.map(|s| s.hi),
        sal_net: e.salary.map(|s| s.net),
        shown: e.drop.is_none(),
        is_new: e.is_new,
        drop_reason: drop,
        region: region_str(region),
        geo: &job.geo,
        analysis_json: analysis,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use chrono::TimeZone;
    use jf_net::clock::FakeClock;
    use jf_net::fetch::{FetchError, FetchFuture, Fetcher, Response};
    use jf_net::limiter::{FixedJitter, Limiter, RateLimits};
    use jf_net::retry::RetryPolicy;
    use jf_sources::sites::cvbankas::{self, Cvbankas};
    use jf_sources::sites::remoteok::{self, RemoteOk};
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    /// Serves the captured fixtures by URL.
    struct Fixtures {
        /// URL → body.
        pages: HashMap<String, String>,
    }

    impl Fetcher for Fixtures {
        fn get<'a>(&'a self, url: &'a str, _t: std::time::Duration) -> FetchFuture<'a> {
            let r = self
                .pages
                .get(url)
                .map(|b| Response {
                    status: 200,
                    body: b.clone(),
                    ..Default::default()
                })
                .ok_or_else(|| FetchError::Network(format!("not served: {url}")));
            Box::pin(async move { r })
        }
    }

    /// Everything a test scan needs.
    struct Rig {
        /// Temp data folder.
        dir: tempfile::TempDir,
        /// Fake clock.
        clock: FakeClock,
        /// Polite client over the fixtures.
        client: PoliteClient,
        /// The two M1 sources.
        sources: Vec<Box<dyn Source>>,
    }

    /// A rig serving the cvbankas listing for "manager" and the Remote OK feed.
    fn rig() -> Rig {
        let clock = FakeClock::new(Utc.with_ymd_and_hms(2026, 12, 8, 9, 0, 0).unwrap());
        let pages = HashMap::from([
            (
                cvbankas::listing_url("manager", 0),
                include_str!("../../../fixtures/cvbankas/listing.html").to_string(),
            ),
            (
                remoteok::FEED_URL.to_string(),
                include_str!("../../../fixtures/remoteok/listing.json").to_string(),
            ),
            (
                DETAIL_URL.to_string(),
                include_str!("../../../fixtures/cvbankas/detail.html").to_string(),
            ),
        ]);
        let limiter = Arc::new(Limiter::new(
            RateLimits::default(),
            Arc::new(clock.clone()),
            Arc::new(FixedJitter(0.0)),
        ));
        let client = PoliteClient::new(
            Arc::new(Fixtures { pages }),
            limiter,
            Arc::new(clock.clone()),
            RetryPolicy::default(),
        );
        Rig {
            dir: tempfile::tempdir().unwrap(),
            clock,
            client,
            sources: vec![Box::new(Cvbankas), Box::new(RemoteOk)],
        }
    }

    /// The cvbankas job whose detail page is captured.
    const DETAIL_URL: &str = "https://www.cvbankas.lt/rinkodaros-ir-turinio-kurimo-specialistas-e-kaune/1-14198416";

    /// A config scanning "manager", one page per keyword.
    fn cfg() -> Config {
        Config {
            keywords: vec!["manager".into()],
            pages_per_keyword: 1,
            ..Config::default()
        }
    }

    /// Run one scan on the rig with `cfg`, collecting events.
    async fn scan(r: &Rig, store: &Mutex<Store>, cfg: &Config) -> (Result<ScanOutcome, ScanError>, Vec<ScanEvent>) {
        let events = Mutex::new(Vec::new());
        let on = |e: ScanEvent| events.lock().unwrap().push(e);
        let lock = r.dir.path().join("scan.lock");
        let env = ScanEnv {
            store,
            client: &r.client,
            clock: &r.clock,
            sources: &r.sources,
            portal_client: None,
            portal_robots: None,
            lock_path: &lock,
        };
        let out = run_scan(cfg, env, &on).await;
        (out, events.into_inner().unwrap())
    }

    #[tokio::test(start_paused = true)]
    async fn offline_scan_end_to_end() {
        let r = rig();
        let store = Mutex::new(Store::open(&r.dir.path().join("jobs.db")).unwrap());
        let (out, events) = scan(&r, &store, &cfg()).await;
        let out = out.unwrap();

        let s = out.stats;
        assert_eq!((s.raw, s.after_exclude, s.analyzed_full), (60, 60, 10));
        assert_eq!(
            s.shown + s.cut_geo + s.cut_salary + s.cut_score,
            60,
            "funnel adds up: {s:?}"
        );
        assert_eq!(s.new, s.shown, "first scan: every shown job is new");
        assert_eq!(
            out.sources
                .iter()
                .map(|x| (x.source.as_str(), x.found))
                .collect::<Vec<_>>(),
            [("cvbankas", 50), ("remoteok", 10)]
        );

        assert_eq!(events[0], ScanEvent::Started { run_id: out.run_id });
        assert!(events.contains(&ScanEvent::Log("cvbankas «manager» page 1: 50".into())));
        assert!(events.contains(&ScanEvent::Log("remoteok: 10".into())));
        assert_eq!(events.last(), Some(&ScanEvent::Phase(Phase::Save)));

        let run = store.lock().unwrap().get_run(out.run_id).unwrap().unwrap();
        assert_eq!((run.status.as_str(), run.regions.as_str()), ("done", "lt,eu"));
        let stats: serde_json::Value = serde_json::from_str(run.stats_json.as_deref().unwrap()).unwrap();
        assert_eq!(stats["raw"], 60);
        let srcs: serde_json::Value = serde_json::from_str(run.sources_json.as_deref().unwrap()).unwrap();
        assert_eq!(srcs[0]["state"]["kind"], "ok");
        assert_eq!(store.lock().unwrap().run_jobs(out.run_id).unwrap().len(), 60);
        assert_eq!(store.lock().unwrap().known_jobs().unwrap().len(), 60);
        let cached = store.lock().unwrap().cached_details().unwrap();
        assert_eq!(cached.len(), 10, "Remote OK descriptions cached");

        // A second scan: same jobs, none new.
        let (again, _) = scan(&r, &store, &cfg()).await;
        let again = again.unwrap();
        assert_eq!(again.stats.new, 0);
        assert!(
            store
                .lock()
                .unwrap()
                .run_jobs(again.run_id)
                .unwrap()
                .iter()
                .all(|j| !j.is_new)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn stop_words_regions_and_sites() {
        let r = rig();
        let store = Mutex::new(Store::open(&r.dir.path().join("jobs.db")).unwrap());
        let mut c = cfg();
        c.exclude = vec!["manager".into()];
        let out = scan(&r, &store, &c).await.0.unwrap();
        assert_eq!(out.stats.raw, 60);
        assert!(out.stats.after_exclude < 60, "stop word removed jobs");

        let mut c = cfg();
        c.regions = vec![Region::Lt];
        let out = scan(&r, &store, &c).await.0.unwrap();
        assert_eq!(out.sources.len(), 1);
        assert_eq!(out.sources[0].source, "cvbankas");

        let mut c = cfg();
        c.sites = vec![jf_core::config::Site::Remoteok];
        let out = scan(&r, &store, &c).await.0.unwrap();
        assert_eq!(
            out.sources.iter().map(|x| x.source.as_str()).collect::<Vec<_>>(),
            ["remoteok"]
        );
    }

    /// A source with a given key and region that finds nothing.
    struct Stub(&'static str, Region);

    impl Source for Stub {
        fn key(&self) -> &str {
            self.0
        }
        fn region(&self) -> Region {
            self.1
        }
        fn collect<'a>(
            &'a self,
            _ctx: &'a jf_sources::source::CollectCtx<'a>,
        ) -> jf_sources::source::BoxFuture<'a, jf_sources::source::Collected> {
            unreachable!("not collected in this test")
        }
    }

    #[test]
    fn portals_pass_the_site_filter() {
        let sources: Vec<Box<dyn Source>> = vec![
            Box::new(Stub("cvbankas", Region::Lt)),
            Box::new(Stub("custom_ex", Region::Eu)),
            Box::new(Stub("custom_lt", Region::Lt)),
        ];
        let mut c = cfg();
        c.sites = vec![Site::Remoteok];
        c.regions = vec![Region::Eu];
        let keys: Vec<&str> = selected(&c, &sources).iter().map(|s| s.key()).collect();
        assert_eq!(keys, ["custom_ex"]);
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_without_keywords_or_while_locked() {
        let r = rig();
        let store = Mutex::new(Store::open(&r.dir.path().join("jobs.db")).unwrap());
        let mut c = cfg();
        c.keywords = vec!["  ".into()];
        assert_eq!(scan(&r, &store, &c).await.0.unwrap_err().code(), "NO_KEYWORDS");

        let _held = ScanLock::try_acquire(&r.dir.path().join("scan.lock")).unwrap();
        assert_eq!(scan(&r, &store, &cfg()).await.0.unwrap_err().code(), "SCAN_RUNNING");
        assert_eq!(
            store.lock().unwrap().latest_done_run().unwrap(),
            None,
            "no run was created"
        );
    }

    #[test]
    fn events_serialise_for_the_ui() {
        let j = |e: &ScanEvent| serde_json::to_string(e).unwrap();
        assert_eq!(
            j(&ScanEvent::Started { run_id: 3 }),
            r#"{"kind":"started","value":{"run_id":3}}"#
        );
        assert_eq!(
            j(&ScanEvent::Phase(Phase::Collect)),
            r#"{"kind":"phase","value":"collect"}"#
        );
        assert_eq!(j(&ScanEvent::Log("x".into())), r#"{"kind":"log","value":"x"}"#);
    }

    /// The scan future can be spawned on a multi-threaded runtime.
    #[test]
    fn scan_future_is_send() {
        fn assert_send<T: Send>(_: &T) {}
        let r = rig();
        let store = Mutex::new(Store::open(&r.dir.path().join("jobs.db")).unwrap());
        let lock = r.dir.path().join("scan.lock");
        let on = |_e: ScanEvent| {};
        let c = cfg();
        let env = ScanEnv {
            store: &store,
            client: &r.client,
            clock: &r.clock,
            sources: &r.sources,
            portal_client: None,
            portal_robots: None,
            lock_path: &lock,
        };
        let fut = run_scan(&c, env, &on);
        assert_send(&fut);
    }

    #[test]
    fn stop_word_rule() {
        let j = Job::new("a", "1", "https://a.lt/jaunesnysis-vadovas/1", "Vadovas").company("Acme");
        assert!(excluded(&j, &["jaunesn".into()]), "URL slug counts");
        assert!(excluded(&j, &["vadov".into()]), "word-start stem");
        assert!(
            !excluded(&j, &["acm".into()]),
            "≤3 chars must be a whole word (spec §6.1)"
        );
        assert!(
            !excluded(&j, &["cme".into(), " ".into()]),
            "mid-word and blank terms never hit"
        );
        assert!(!excluded(&j, &[]));
    }

    #[tokio::test(start_paused = true)]
    async fn detail_pages_fill_descriptions_within_caps() {
        let r = rig();
        let store = Mutex::new(Store::open(&r.dir.path().join("jobs.db")).unwrap());
        let mut c = cfg();
        c.keywords = vec!["rinkodaros".into()];
        c.profile.target_roles = vec!["turinio kurimo".into()];
        c.max_details = 1;
        // The listing for "rinkodaros" is the captured "manager" page.
        let mut pages = HashMap::new();
        pages.insert(
            cvbankas::listing_url("rinkodaros", 0),
            include_str!("../../../fixtures/cvbankas/listing.html").to_string(),
        );
        pages.insert(
            DETAIL_URL.to_string(),
            include_str!("../../../fixtures/cvbankas/detail.html").to_string(),
        );
        let limiter = Arc::new(Limiter::new(
            RateLimits::default(),
            Arc::new(r.clock.clone()),
            Arc::new(FixedJitter(0.0)),
        ));
        let client = PoliteClient::new(
            Arc::new(Fixtures { pages }),
            limiter,
            Arc::new(r.clock.clone()),
            RetryPolicy::default(),
        );
        let r = Rig {
            client,
            sources: vec![Box::new(Cvbankas)],
            ..r
        };
        let (out, events) = scan(&r, &store, &c).await;
        let out = out.unwrap();
        assert!(events.contains(&ScanEvent::Phase(Phase::Details)));
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ScanEvent::Log(l) if l.starts_with("📄 cvbankas Rinkodaros")))
        );
        assert_eq!(out.stats.analyzed_full, 1);
        let cb = &out.sources[0];
        assert_eq!(cb.requests, 2, "listing + one detail page");
        assert!(cb.queued > 0, "the other matching jobs wait for the next scan");
        let jobs = store.lock().unwrap().cached_details().unwrap();
        assert!(
            jobs.get("cvbankas:1-14198416")
                .is_some_and(|d| d.description.len() > 200)
        );
        // The detail page's "Siųsti CV" link is stored as the apply link (D63).
        let rows = store.lock().unwrap().run_all_results(out.run_id).unwrap();
        let opened = rows.iter().find(|r| r.result.job_id == "cvbankas:1-14198416").unwrap();
        assert_eq!(
            opened.job.apply_url,
            "https://www.cvbankas.lt/kandidatuoti-neuzsiregistravus-14198416"
        );

        // Next scan: the description comes from the cache, the next job is opened.
        let (out2, _) = scan(&r, &store, &c).await;
        assert!(out2.unwrap().stats.analyzed_full >= 1);
    }

    #[test]
    fn age_limit() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        let job = |details: &str| Job::new("cvbankas", "1-1", "https://x.lt/a/1-1", "PM").details(details);
        assert!(too_old(&job("prieš 31 d. · Vilnius"), 30, today));
        assert!(
            !too_old(&job("prieš 30 d. · Vilnius"), 30, today),
            "exactly the limit is kept"
        );
        assert!(!too_old(&job("Vilnius"), 30, today), "no age → kept");
        assert!(!too_old(&job("prieš 2 mėn."), 0, today), "0 = no limit");
        let dated = job("").posted(chrono::NaiveDate::from_ymd_opt(2026, 10, 1));
        assert!(too_old(&dated, 30, today));
    }

    /// Old listings are dropped before detail pages: none opened, none stored.
    #[tokio::test(start_paused = true)]
    async fn old_ads_are_not_scanned() {
        let r = rig();
        let store = Mutex::new(Store::open(&r.dir.path().join("jobs.db")).unwrap());
        let mut c = cfg();
        c.max_age_days = 1; // the fixtures' ads are 0–17 days old (clock 2026-12-08)
        let (out, events) = scan(&r, &store, &c).await;
        let out = out.unwrap();
        assert_eq!((out.stats.cut_age, out.stats.analyzed_full), (38, 0), "{:?}", out.stats);
        assert_eq!(out.stats.raw, out.stats.after_exclude + out.stats.cut_age);
        assert!(
            events.iter().any(
                |e| matches!(e, ScanEvent::Log(l) if l.starts_with("⏭ skipped") && l.ends_with("older than 1 days"))
            )
        );
        let kept = store.lock().unwrap().known_jobs().unwrap().len();
        assert_eq!(kept, out.stats.after_exclude, "skipped ads are not stored");
    }

    #[test]
    fn picking_details() {
        let job =
            |id: &str, site: &str, title: &str| (Job::new(site, id, &format!("https://x.lt/{id}"), title), Region::Lt);
        let mut with_desc = job("4", "a", "Project manager");
        with_desc.0 = with_desc.0.description("known");
        let pool = vec![
            job("1", "a", "Cook"),
            job("2", "a", "Project manager"),
            job("3", "linkedin", "IT project manager"),
            with_desc,
            job("5", "linkedin", "Project lead"),
            job("6", "a", "Manager"),
        ];
        let mut c = Config {
            keywords: vec!["project manager".into()],
            max_details_per_site: BTreeMap::from([("linkedin".into(), 1)]),
            ..Config::default()
        };
        c.profile.target_roles = vec!["it project manager".into()];
        let (picked, queued) = pick_details(&pool, &c);
        assert_eq!(
            picked,
            [2, 1, 5],
            "highest score first; linkedin capped at 1; cook and known skipped"
        );
        assert_eq!(queued.get("linkedin"), Some(&1));
        c.max_details = 1;
        let (picked, queued) = pick_details(&pool, &c);
        assert_eq!(picked, [2]);
        assert_eq!(queued.values().sum::<usize>(), 3);
    }

    #[test]
    fn english_twins_for_eu_sources() {
        let kws: Vec<String> = vec![
            "projektų vadovė".into(),
            "project manager".into(),
            "scrum master".into(),
        ];
        let twins = BTreeMap::from([("projektų vadovė".to_string(), "project manager".to_string())]);
        assert_eq!(english_keywords(&kws, &twins), ["project manager", "scrum master"]);
        assert_eq!(english_keywords(&kws, &BTreeMap::new()), kws);
        assert!(uses_english(&Stub("jobicy", Region::Eu)));
        assert!(uses_english(&Stub("linkedin", Region::Lt)));
        assert!(!uses_english(&Stub("cvbankas", Region::Lt)));
        assert!(!uses_english(&Stub("custom_x", Region::Lt)));
    }

    #[tokio::test(start_paused = true)]
    async fn rescore_without_network() {
        use crate::rescore::{RESCORE_REGIONS, rescore};
        let r = rig();
        let store = Mutex::new(Store::open(&r.dir.path().join("jobs.db")).unwrap());
        let lock = r.dir.path().join("scan.lock");
        let none = |_: ScanEvent| {};
        assert_eq!(
            rescore(&cfg(), &store, &r.clock, &lock, &none).unwrap_err().code(),
            "NO_SCAN_YET"
        );
        let first = scan(&r, &store, &cfg()).await.0.unwrap();

        // Same settings: same results, still new; a new run marked rescore.
        let events = Mutex::new(Vec::new());
        let on = |e: ScanEvent| events.lock().unwrap().push(e);
        let again = rescore(&cfg(), &store, &r.clock, &lock, &on).unwrap();
        assert_ne!(again.run_id, first.run_id);
        assert_eq!(again.stats.rescore_of, Some(first.run_id));
        assert_eq!(
            (again.stats.shown, again.stats.new, again.stats.raw),
            (first.stats.shown, first.stats.new, 60)
        );
        assert_eq!(again.sources, first.sources);
        assert_eq!(events.lock().unwrap()[0], ScanEvent::Started { run_id: again.run_id });
        let run = store.lock().unwrap().get_run(again.run_id).unwrap().unwrap();
        assert_eq!((run.status.as_str(), run.regions.as_str()), ("done", RESCORE_REGIONS));
        let stats: serde_json::Value = serde_json::from_str(run.stats_json.as_deref().unwrap()).unwrap();
        assert_eq!(stats["rescore_of"], first.run_id);

        // Stop word "manager": jobs drop; relaxing it again (re-score of a
        // re-score) brings them back from the original scan (D44).
        let mut strict = cfg();
        strict.exclude = vec!["manager".into()];
        let cut = rescore(&strict, &store, &r.clock, &lock, &none).unwrap();
        assert!(cut.stats.after_exclude < 60);
        assert_eq!(cut.stats.rescore_of, Some(first.run_id));
        let back = rescore(&cfg(), &store, &r.clock, &lock, &none).unwrap();
        assert_eq!(
            (back.stats.after_exclude, back.stats.rescore_of),
            (60, Some(first.run_id))
        );
        assert_eq!(store.lock().unwrap().run_jobs(back.run_id).unwrap().len(), 60);

        // Refused while a scan holds the lock.
        let _held = ScanLock::try_acquire(&lock).unwrap();
        assert_eq!(
            rescore(&cfg(), &store, &r.clock, &lock, &none).unwrap_err().code(),
            "SCAN_RUNNING"
        );
    }

    /// A full offline scan (6.6): fixtures + fake clock, with a detail page,
    /// then reports. Returns stats, sources, phase order, CSV and HTML.
    async fn full_scan() -> (RunStats, Vec<SourceStatus>, Vec<Phase>, String, String) {
        let r = rig();
        let store = Mutex::new(Store::open(&r.dir.path().join("jobs.db")).unwrap());
        let mut c = cfg();
        c.profile.target_roles = vec!["rinkodaros ir turinio".into()];
        c.max_details = 1;
        let (out, events) = scan(&r, &store, &c).await;
        let out = out.unwrap();
        let phases = events
            .iter()
            .filter_map(|e| if let ScanEvent::Phase(p) = e { Some(*p) } else { None })
            .collect();
        let paths = crate::report::write_run_reports(r.dir.path(), &store, out.run_id, &c).unwrap();
        let csv = std::fs::read_to_string(&paths.csv).unwrap();
        let html = std::fs::read_to_string(&paths.latest).unwrap();
        (out.stats, out.sources, phases, csv, html)
    }

    #[tokio::test(start_paused = true)]
    async fn end_to_end_with_reports_is_deterministic() {
        let (stats, sources, phases, csv, html) = full_scan().await;
        assert_eq!(
            phases,
            [Phase::Collect, Phase::Details, Phase::Analyse, Phase::Save],
            "§5 order"
        );
        assert_eq!(
            stats.shown + stats.cut_geo + stats.cut_salary + stats.cut_score,
            stats.after_exclude,
            "funnel adds up"
        );
        assert_eq!(stats.analyzed_full, 11, "10 Remote OK + 1 detail page");
        assert_eq!(csv.lines().count(), 61, "header + every collected job");
        assert!(html.contains(&format!("Shown: {} new, 0 history", stats.new)));
        assert!(sources[0].queued > 0 && sources[0].last_error.is_none(), "{sources:?}");
        assert!(html.contains("<td>cvbankas</td><td class=\"num\">50</td><td class=\"num\">2</td>"));
        insta::assert_json_snapshot!("e2e_stats_sources", (stats, &sources));
        insta::assert_snapshot!("e2e_csv", csv);

        // Same inputs → same outputs.
        let (stats2, sources2, _, csv2, html2) = full_scan().await;
        assert_eq!((stats2, sources2, csv2, html2), (stats, sources, csv, html));
    }

    /// Reset completeness (plan 7.4, CLAUDE.md "add every new artifact"):
    /// everything a scan, its reports, progress and a CV upload + apply write
    /// is a known artifact, and reset leaves an empty, verified folder.
    #[tokio::test(start_paused = true)]
    async fn reset_removes_every_artifact() {
        use jf_platform::constants::{CONFIG_BACKUP_FILE, CONFIG_FILE, CV_PROFILE_FILE, DB_FILE, SCAN_STATE_FILE};
        use jf_platform::reset::{ResetHooks, is_known_artifact, reset_all};
        let r = rig();
        let data = r.dir.path().to_path_buf();
        let store = Mutex::new(Store::open(&data.join(DB_FILE)).unwrap());
        let progress = crate::progress::Progress::new(Arc::new(r.clock.clone()), Some(data.join(SCAN_STATE_FILE)));
        let lock = data.join("scan.lock");
        let on = |e: ScanEvent| progress.on(&e);
        let env = ScanEnv {
            store: &store,
            client: &r.client,
            clock: &r.clock,
            sources: &r.sources,
            portal_client: None,
            portal_robots: None,
            lock_path: &lock,
        };
        let out = run_scan(&cfg(), env, &on).await.unwrap();
        crate::report::write_run_reports(&data, &store, out.run_id, &cfg()).unwrap();
        // CV upload, profile state and apply (config + backup).
        let cv = include_bytes!("../../../fixtures/cv/sample.txt");
        jf_cv::store::store_cv(&data, jf_cv::extract::CvFormat::Txt, cv).unwrap();
        let text = String::from_utf8_lossy(cv);
        let profile = jf_cv::parse::parse_cv(&text, 2026);
        let patch = jf_cv::profile::build_profile_patch(&profile, &Config::default(), None);
        jf_cv::profile::apply_patch(&data.join(CONFIG_FILE), &data.join(CONFIG_BACKUP_FILE), &patch).unwrap();
        let state = jf_cv::profile::CvState {
            file_name: "sample.txt".into(),
            uploaded_at: String::new(),
            profile,
            patch,
            applied: true,
            applied_at: None,
        };
        jf_cv::profile::save_state(&data.join(CV_PROFILE_FILE), &state).unwrap();
        // A scan still "running": its state file is on disk.
        progress.on(&ScanEvent::Started { run_id: 99 });

        let names: Vec<String> = std::fs::read_dir(&data)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(names.len() >= 8, "{names:?}");
        for n in &names {
            assert!(
                is_known_artifact(n),
                "unknown artifact {n}: add it to jf_platform::reset::ARTIFACTS"
            );
        }

        /// Hooks over the test's store.
        struct H<'a>(&'a Mutex<Store>);
        impl ResetHooks for H<'_> {
            fn scanning(&self) -> bool {
                false
            }
            fn remove_schedule(&mut self) -> Result<(), String> {
                Ok(())
            }
            fn schedule_installed(&self) -> bool {
                false
            }
            fn close_logging(&mut self) {}
            fn close_database(&mut self) {
                *self.0.lock().unwrap() = Store::open(Path::new(":memory:")).unwrap();
            }
            fn clear_memory(&mut self) {}
        }
        let report = reset_all(&data, &[], &mut H(&store), "DELETE", "DELETE").unwrap();
        assert!(report.clean() && report.errors.is_empty(), "{report:?}");
        assert_eq!(std::fs::read_dir(&data).unwrap().count(), 0);
    }
}
