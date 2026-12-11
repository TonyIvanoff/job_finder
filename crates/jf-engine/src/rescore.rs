//! Re-score without scanning (spec §5 "Re-score", plan 6.4): the jobs of the
//! last completed scan, stop words and the current profile/settings applied
//! again, no network, saved as a new run with `regions = "rescore"` and
//! `stats.rescore_of`.
//!
//! A re-score of a re-score goes back to the scan it came from (D44): stop
//! words dropped by one re-score must come back when they are relaxed.

use crate::scan::{
    Phase, RunStats, ScanError, ScanEvent, ScanOutcome, acquire, analysis_json, db, excluded, result_row, stamp,
};
use chrono::Duration;
use jf_core::config::{Config, Region};
use jf_core::evaluate::{PoolJob, evaluate};
use jf_core::job::JobText;
use jf_core::salary::RawSalary;
use jf_net::clock::Clock;
use jf_sources::job::Job;
use jf_sources::source::SourceStatus;
use jf_store::queries::RunJob;
use jf_store::results::ResultRow;
use jf_store::runs::{RunSave, RunStatus};
use jf_store::{Store, StoreError};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

/// Stored `regions` of a re-score run.
pub const RESCORE_REGIONS: &str = "rescore";

/// Most re-score links followed back to a scan (guards a broken chain).
const MAX_CHAIN: usize = 1000;

/// The scan whose jobs a re-score uses: the last completed run, or, if that
/// is a re-score, the scan it came from.
fn source_scan(store: &Store) -> Result<Option<i64>, StoreError> {
    let mut id = store.latest_done_run()?;
    for _ in 0..MAX_CHAIN {
        let Some(run) = id.and_then(|i| store.get_run(i).transpose()).transpose()? else {
            return Ok(None);
        };
        if run.regions != RESCORE_REGIONS {
            return Ok(Some(run.id));
        }
        id = run
            .stats_json
            .as_deref()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
            .and_then(|v| v.get("rescore_of").and_then(serde_json::Value::as_i64));
    }
    Ok(None)
}

/// A stored job back as a [`Job`] (with its stored description and salary).
fn job_of(r: &RunJob) -> Job {
    Job {
        id: r.job_id.clone(),
        site: r.site.clone(),
        url: r.url.clone(),
        title: r.title.clone(),
        company: r.company.clone(),
        details: r.details.clone(),
        geo: r.geo.clone(),
        description: r.description.clone(),
        salary: r
            .salary_json
            .as_deref()
            .and_then(|s| serde_json::from_str::<RawSalary>(s).ok()),
        // Not needed for scoring; a rescore stores no jobs.
        apply_url: None,
        // A rescore re-scores what the scan kept; no new age cut.
        posted: None,
    }
}

/// The stored region; unknown text counts as Lithuania.
fn region_of(s: &str) -> Region {
    if s == "eu" { Region::Eu } else { Region::Lt }
}

/// Re-score the last completed scan with `cfg`. Takes the scan lock, so it is
/// refused (`SCAN_RUNNING`) while a scan runs; `NO_SCAN_YET` without a
/// completed scan.
pub fn rescore(
    cfg: &Config,
    store: &Mutex<Store>,
    clock: &dyn Clock,
    lock_path: &Path,
    on: &(dyn Fn(ScanEvent) + Send + Sync),
) -> Result<ScanOutcome, ScanError> {
    let _lock = acquire(lock_path)?;
    let Some(of) = db(store, |s| source_scan(s))? else {
        return Err(ScanError::NoScanYet);
    };
    let (rows, of_run) = db(store, |s| Ok((s.run_jobs(of)?, s.get_run(of)?)))?;
    let sources: Vec<SourceStatus> = of_run
        .and_then(|r| r.sources_json)
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    let started = clock.wall();
    let now = stamp(started);
    let window_start = stamp(started - Duration::hours(i64::from(cfg.new_window_hours)));
    let run_id = db(store, |s| s.create_run(&now, RESCORE_REGIONS))?;
    on(ScanEvent::Started { run_id });

    // Jobs new in that scan stay new; the rest keep their first-seen time.
    let seen: HashMap<String, String> = rows
        .iter()
        .filter(|r| !r.is_new)
        .map(|r| (r.job_id.clone(), r.first_seen.clone()))
        .collect();
    let mut stats = RunStats {
        raw: rows.len(),
        rescore_of: Some(of),
        ..RunStats::default()
    };
    let pool: Vec<(Job, Region)> = rows
        .iter()
        .map(|r| (job_of(r), region_of(&r.region)))
        .filter(|(j, _)| !excluded(j, &cfg.exclude))
        .collect();
    stats.after_exclude = pool.len();
    stats.analyzed_full = pool.iter().filter(|(j, _)| j.description.is_some()).count();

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

    on(ScanEvent::Phase(Phase::Save));
    let drops: Vec<Option<String>> = eval.jobs.iter().map(|e| e.drop.as_ref().map(|d| d.text())).collect();
    let analyses: Vec<String> = eval.jobs.iter().map(|e| analysis_json(&e.analysis)).collect();
    let result_rows: Vec<ResultRow<'_>> = pool
        .iter()
        .zip(&eval.jobs)
        .zip(drops.iter().zip(&analyses))
        .map(|(((j, region), e), (drop, analysis))| result_row(j, *region, e, drop.as_deref(), analysis))
        .collect();
    let stats_json = serde_json::to_string(&stats).unwrap_or_else(|_| "{}".into());
    let sources_json = serde_json::to_string(&sources).unwrap_or_else(|_| "[]".into());
    let finished = stamp(clock.wall());
    let save = RunSave {
        run_id,
        finished: &finished,
        jobs: &[],
        results: &result_rows,
        stats_json: &stats_json,
        sources_json: &sources_json,
    };
    if let Err(e) = db(store, |s| s.save_run(&save)) {
        let _ = db(store, |s| {
            s.finish_run(run_id, &finished, RunStatus::Interrupted, &stats_json, &sources_json)
        });
        return Err(e.into());
    }
    Ok(ScanOutcome { run_id, stats, sources })
}
