//! Read queries for the UI and the engine (spec §11, plan tasks 2.6–2.8; the
//! old app's `server.py` queries).

use crate::{Store, StoreError};
use rusqlite::{OptionalExtension, Row, params};

/// A stored run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunInfo {
    /// Run id.
    pub id: i64,
    /// Start time.
    pub started: String,
    /// End time, once finished.
    pub finished: Option<String>,
    /// Regions scanned (`lt,eu`) or `rescore`.
    pub regions: String,
    /// `running` / `done` / `interrupted`.
    pub status: String,
    /// Stats JSON, once finished.
    pub stats_json: Option<String>,
    /// Per-source status JSON, once finished.
    pub sources_json: Option<String>,
}

/// A stored result row.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredResult {
    /// Run id.
    pub run_id: i64,
    /// Job id.
    pub job_id: String,
    /// TOPSIS score (4 decimals).
    pub score: f64,
    /// Fit (4 decimals).
    pub fit: f64,
    /// Monthly gross salary low bound, EUR.
    pub sal_lo: Option<u32>,
    /// Monthly gross salary high bound, EUR.
    pub sal_hi: Option<u32>,
    /// Converted from net.
    pub sal_net: Option<bool>,
    /// Shown in that run.
    pub shown: bool,
    /// New in that run.
    pub is_new: bool,
    /// Why it was hidden.
    pub drop_reason: Option<String>,
    /// Region of the source.
    pub region: String,
    /// Location text.
    pub geo: String,
    /// Analysis JSON.
    pub analysis_json: String,
}

/// The listing fields of a stored job shown next to a result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobListing {
    /// Title.
    pub title: String,
    /// Company.
    pub company: String,
    /// URL.
    pub url: String,
    /// Source key.
    pub site: String,
    /// Listing details.
    pub details: String,
    /// First time seen.
    pub first_seen: String,
    /// Last time seen.
    pub last_seen: String,
}

/// A result joined with its job.
#[derive(Debug, Clone, PartialEq)]
pub struct ResultWithJob {
    /// The result row.
    pub result: StoredResult,
    /// The job's listing fields.
    pub job: JobListing,
}

/// Result + job columns, in the order [`result_with_job`] reads them.
pub(crate) const RESULT_JOB_COLS: &str = "r.run_id, r.job_id, r.score, r.fit, r.sal_lo, r.sal_hi,
    r.sal_net, r.shown, r.is_new, r.drop_reason, r.region, r.geo, r.analysis,
    j.title, j.company, j.url, j.site, j.details, j.first_seen, j.last_seen";

/// Read a [`RESULT_JOB_COLS`] row. NULL text columns read as empty strings
/// (the old app wrote `None` for some of them).
pub(crate) fn result_with_job(r: &Row<'_>) -> rusqlite::Result<ResultWithJob> {
    let text = |i: usize| -> rusqlite::Result<String> { Ok(r.get::<_, Option<String>>(i)?.unwrap_or_default()) };
    Ok(ResultWithJob {
        result: StoredResult {
            run_id: r.get(0)?,
            job_id: r.get(1)?,
            score: r.get::<_, Option<f64>>(2)?.unwrap_or(0.0),
            fit: r.get::<_, Option<f64>>(3)?.unwrap_or(0.0),
            sal_lo: r.get(4)?,
            sal_hi: r.get(5)?,
            sal_net: r.get(6)?,
            shown: r.get::<_, Option<bool>>(7)?.unwrap_or(false),
            is_new: r.get::<_, Option<bool>>(8)?.unwrap_or(false),
            drop_reason: r.get(9)?,
            region: text(10)?,
            geo: text(11)?,
            analysis_json: r.get::<_, Option<String>>(12)?.unwrap_or_else(|| "{}".into()),
        },
        job: JobListing {
            title: text(13)?,
            company: text(14)?,
            url: text(15)?,
            site: text(16)?,
            details: text(17)?,
            first_seen: text(18)?,
            last_seen: text(19)?,
        },
    })
}

/// Read a full `runs` row (`id, started, finished, regions, status, stats,
/// sources`).
pub(crate) fn run_info(r: &Row<'_>) -> rusqlite::Result<RunInfo> {
    Ok(RunInfo {
        id: r.get(0)?,
        started: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
        finished: r.get(2)?,
        regions: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
        status: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
        stats_json: r.get(5)?,
        sources_json: r.get(6)?,
    })
}

/// Runs listed in the summary (spec §11.4 Scans tab: last 30).
pub const SUMMARY_RUNS: u32 = 30;

/// Completed runs in the chart (spec §11.2: last 20).
pub const CHART_RUNS: u32 = 20;

/// All-time totals for the stats cards (spec §11.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Totals {
    /// Jobs in the database.
    pub jobs_total: i64,
    /// Distinct jobs ever shown.
    pub matched_total: i64,
    /// Completed (`done`) scans.
    pub runs_total: i64,
}

/// The data behind the header, stats cards and Scans/Sources tabs (old
/// `api_summary`, minus app state).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    /// The last 30 runs of any status, newest first.
    pub runs: Vec<RunInfo>,
    /// The newest completed run.
    pub latest_run: Option<i64>,
    /// All-time totals.
    pub totals: Totals,
    /// Per-source status JSON of the newest completed run.
    pub latest_sources_json: Option<String>,
}

/// One bar of the scans chart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartPoint {
    /// Run id.
    pub run_id: i64,
    /// Start time (date label).
    pub started: String,
    /// Jobs shown in that run.
    pub shown: i64,
    /// Of those, new.
    pub new: i64,
}

impl Store {
    /// The summary for the window header and cards (task 2.7).
    pub fn summary(&self) -> Result<Summary, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, started, finished, regions, status, stats, sources FROM runs
             ORDER BY id DESC LIMIT ?1",
        )?;
        let runs = stmt
            .query_map([SUMMARY_RUNS], run_info)?
            .collect::<Result<Vec<_>, _>>()?;
        let latest_run = self.latest_done_run()?;
        let latest_sources_json = match latest_run {
            Some(id) => self.get_run(id)?.and_then(|r| r.sources_json),
            None => None,
        };
        let totals = self.conn.query_row(
            "SELECT (SELECT count(*) FROM jobs),
                    (SELECT count(DISTINCT job_id) FROM results WHERE shown = 1),
                    (SELECT count(*) FROM runs WHERE status = 'done')",
            [],
            |r| {
                Ok(Totals {
                    jobs_total: r.get(0)?,
                    matched_total: r.get(1)?,
                    runs_total: r.get(2)?,
                })
            },
        )?;
        Ok(Summary {
            runs,
            latest_run,
            totals,
            latest_sources_json,
        })
    }

    /// The last 20 completed runs, oldest first, with shown/new counts taken
    /// from their results (spec §11.2 chart).
    pub fn chart(&self) -> Result<Vec<ChartPoint>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, started,
                    (SELECT count(*) FROM results WHERE run_id = runs.id AND shown = 1),
                    (SELECT count(*) FROM results WHERE run_id = runs.id AND shown = 1 AND is_new = 1)
             FROM (SELECT id, started FROM runs WHERE status = 'done' ORDER BY id DESC LIMIT ?1) AS runs
             ORDER BY id",
        )?;
        let points = stmt.query_map([CHART_RUNS], |r| {
            Ok(ChartPoint {
                run_id: r.get(0)?,
                started: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                shown: r.get(2)?,
                new: r.get(3)?,
            })
        })?;
        Ok(points.collect::<Result<_, _>>()?)
    }

    /// The newest run with status `done`, if any (old `latest_run_id`).
    pub fn latest_done_run(&self) -> Result<Option<i64>, StoreError> {
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM runs WHERE status = 'done' ORDER BY id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// One run by id.
    pub fn get_run(&self, id: i64) -> Result<Option<RunInfo>, StoreError> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, started, finished, regions, status, stats, sources FROM runs WHERE id = ?1",
                [id],
                run_info,
            )
            .optional()?)
    }

    /// The shown results of a run with their jobs, new first, then best score
    /// (old `api_results`).
    pub fn run_results(&self, run_id: i64) -> Result<Vec<ResultWithJob>, StoreError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {RESULT_JOB_COLS} FROM results r JOIN jobs j ON j.id = r.job_id
             WHERE r.run_id = ?1 AND r.shown = 1
             ORDER BY r.is_new DESC, r.score DESC"
        ))?;
        let rows = stmt.query_map(params![run_id], result_with_job)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::jobs::JobRow;
    use crate::results::ResultRow;
    use crate::runs::RunStatus;

    /// A temp store.
    pub(crate) fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("jobs.db")).unwrap();
        (dir, store)
    }

    /// Store listing-only jobs with the given ids at `now`.
    pub(crate) fn add_jobs(store: &mut Store, ids: &[&str], now: &str) {
        let rows: Vec<JobRow<'_>> = ids
            .iter()
            .map(|id| JobRow {
                id,
                site: "cvbankas",
                url: "https://x.lt/j",
                title: id,
                ..Default::default()
            })
            .collect();
        store.upsert_jobs(&rows, now).unwrap();
    }

    /// Record a finished run with `(job_id, score, shown, is_new)` results.
    pub(crate) fn add_run(
        store: &mut Store,
        started: &str,
        status: RunStatus,
        results: &[(&str, f64, bool, bool)],
    ) -> i64 {
        let id = store.create_run(started, "lt").unwrap();
        let rows: Vec<ResultRow<'_>> = results
            .iter()
            .map(|&(job_id, score, shown, is_new)| ResultRow {
                job_id,
                score,
                shown,
                is_new,
                region: "lt",
                analysis_json: "{}",
                ..Default::default()
            })
            .collect();
        store.insert_results(id, &rows).unwrap();
        if status != RunStatus::Running {
            store.finish_run(id, started, status, r#"{"shown":1}"#, "{}").unwrap();
        }
        id
    }

    /// Latest done run skips running/interrupted ones; none → `None`.
    #[test]
    fn latest_done_run_and_get_run() {
        let (_dir, mut store) = store();
        assert_eq!(store.latest_done_run().unwrap(), None);
        let done = add_run(&mut store, "t1", RunStatus::Done, &[]);
        add_run(&mut store, "t2", RunStatus::Interrupted, &[]);
        add_run(&mut store, "t3", RunStatus::Running, &[]);
        assert_eq!(store.latest_done_run().unwrap(), Some(done));

        let run = store.get_run(done).unwrap().unwrap();
        assert_eq!(
            run,
            RunInfo {
                id: done,
                started: "t1".into(),
                finished: Some("t1".into()),
                regions: "lt".into(),
                status: "done".into(),
                stats_json: Some(r#"{"shown":1}"#.into()),
                sources_json: Some("{}".into()),
            }
        );
        assert_eq!(store.get_run(99).unwrap(), None);
    }

    /// Run results: shown only, joined with jobs, new first then by score.
    #[test]
    fn run_results_order_and_join() {
        let (_dir, mut store) = store();
        add_jobs(&mut store, &["a:1", "a:2", "a:3", "a:4"], "2026-12-07T09:00:00");
        let run = add_run(
            &mut store,
            "t",
            RunStatus::Done,
            &[
                ("a:1", 0.9, true, false),
                ("a:2", 0.6, true, true),
                ("a:3", 0.7, true, true),
                ("a:4", 0.95, false, true),
            ],
        );
        let rows = store.run_results(run).unwrap();
        let ids: Vec<&str> = rows.iter().map(|r| r.result.job_id.as_str()).collect();
        assert_eq!(ids, vec!["a:3", "a:2", "a:1"]);
        assert_eq!(rows[0].job.title, "a:3");
        assert_eq!(rows[0].job.first_seen, "2026-12-07T09:00:00");
        assert!(rows[0].result.shown && rows[0].result.is_new);
        assert!(store.run_results(run + 1).unwrap().is_empty());
    }

    /// Summary: last 30 runs newest first, totals, latest done run + sources;
    /// the empty database gives zeros.
    #[test]
    fn summary_totals_and_runs() {
        let (_dir, mut store) = store();
        let empty = store.summary().unwrap();
        assert!(empty.runs.is_empty());
        assert_eq!(
            (empty.latest_run, empty.totals, empty.latest_sources_json),
            (None, Totals::default(), None)
        );

        add_jobs(&mut store, &["a:1", "a:2", "a:3"], "t0");
        let r1 = add_run(
            &mut store,
            "t1",
            RunStatus::Done,
            &[("a:1", 0.9, true, true), ("a:2", 0.3, false, true)],
        );
        let r2 = add_run(
            &mut store,
            "t2",
            RunStatus::Done,
            &[("a:1", 0.9, true, false), ("a:3", 0.8, true, true)],
        );
        store
            .finish_run(r2, "t2", RunStatus::Done, "{}", r#"{"cvbankas":{"found":2}}"#)
            .unwrap();
        add_run(&mut store, "t3", RunStatus::Interrupted, &[]);

        let s = store.summary().unwrap();
        let ids: Vec<i64> = s.runs.iter().map(|r| r.id).collect();
        assert_eq!(ids, vec![r2 + 1, r2, r1]);
        assert_eq!(s.latest_run, Some(r2));
        assert_eq!(s.latest_sources_json.as_deref(), Some(r#"{"cvbankas":{"found":2}}"#));
        assert_eq!(
            s.totals,
            Totals {
                jobs_total: 3,
                matched_total: 2,
                runs_total: 2
            }
        );

        // Only the last 30 runs are listed.
        for i in 0..35 {
            add_run(&mut store, &format!("x{i}"), RunStatus::Done, &[]);
        }
        let s = store.summary().unwrap();
        assert_eq!(s.runs.len(), SUMMARY_RUNS as usize);
        assert_eq!(s.totals.runs_total, 37);
    }

    /// Chart: last 20 done runs, oldest first, shown/new from results.
    #[test]
    fn chart_last_done_runs() {
        let (_dir, mut store) = store();
        assert!(store.chart().unwrap().is_empty());
        add_jobs(&mut store, &["a:1", "a:2"], "t0");
        let first = add_run(
            &mut store,
            "t1",
            RunStatus::Done,
            &[("a:1", 0.9, true, true), ("a:2", 0.8, true, false)],
        );
        add_run(&mut store, "t2", RunStatus::Interrupted, &[("a:1", 0.9, true, true)]);
        let pts = store.chart().unwrap();
        assert_eq!(
            pts,
            vec![ChartPoint {
                run_id: first,
                started: "t1".into(),
                shown: 2,
                new: 1
            }]
        );

        for i in 0..25 {
            add_run(&mut store, &format!("d{i:02}"), RunStatus::Done, &[]);
        }
        let pts = store.chart().unwrap();
        assert_eq!(pts.len(), CHART_RUNS as usize);
        assert_eq!(pts.first().map(|p| p.started.as_str()), Some("d05"));
        assert_eq!(pts.last().map(|p| p.started.as_str()), Some("d24"));
    }
}
