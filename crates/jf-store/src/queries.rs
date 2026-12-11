//! Read queries for the UI and the engine (spec §11, plan tasks 2.6–2.8).

use crate::{Store, StoreError};
use rusqlite::{OptionalExtension, Row, params};
use std::collections::HashMap;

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
#[derive(Debug, Clone, PartialEq, Eq, Default)]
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
    /// Apply link; empty = none known (the UI then opens `url`).
    pub apply_url: String,
    /// The user's favourite.
    pub favourite: bool,
    /// The user's status: `applied` / `rejected`; empty = none.
    pub status: String,
    /// When the job was archived; empty = not archived.
    pub archived_at: String,
}

/// A result joined with its job.
#[derive(Debug, Clone, PartialEq)]
pub struct ResultWithJob {
    /// The result row.
    pub result: StoredResult,
    /// The job's listing fields.
    pub job: JobListing,
}

/// Result + job + marks columns, in the order [`result_with_job`] reads
/// them. The query joins `jobs j` and `LEFT JOIN marks m` ([`MARKS_JOIN`]).
pub(crate) const RESULT_JOB_COLS: &str = "r.run_id, r.job_id, r.score, r.fit, r.sal_lo, r.sal_hi,
    r.sal_net, r.shown, r.is_new, r.drop_reason, r.region, r.geo, r.analysis,
    j.title, j.company, j.url, j.site, j.details, j.first_seen, j.last_seen,
    j.apply_url, m.favourite, m.status, m.archived_at";

/// Number of [`RESULT_JOB_COLS`] columns; extra columns follow from here.
const RESULT_JOB_LEN: usize = 24;

/// The marks join used with [`RESULT_JOB_COLS`].
const MARKS_JOIN: &str = "LEFT JOIN marks m ON m.job_id = r.job_id";

/// Read a [`RESULT_JOB_COLS`] row. NULL text columns read as empty strings.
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
            apply_url: text(20)?,
            favourite: r.get::<_, Option<bool>>(21)?.unwrap_or(false),
            status: text(22)?,
            archived_at: text(23)?,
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
    /// Jobs marked favourite.
    pub favourites: i64,
    /// Jobs marked applied.
    pub applied: i64,
    /// Jobs marked rejected.
    pub rejected: i64,
    /// Jobs in the archive.
    pub archived: i64,
}

/// The data behind the header, stats cards and Scans/Sources tabs (app state
/// excluded).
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

/// A job in the full history (spec §11.4 "Full history").
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryRow {
    /// The job's latest **shown** result, with the job.
    pub latest: ResultWithJob,
    /// In how many runs it was shown.
    pub times_matched: i64,
    /// Whether the newest completed run collected it (shown or not).
    pub in_latest: bool,
    /// The run that first showed it (its History group).
    pub first_run: i64,
    /// When that run started (ISO).
    pub first_run_started: String,
}

/// Which jobs a history-shaped list holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HistoryKind {
    /// Not archived (Full history).
    Active,
    /// Archived.
    Archived,
    /// Favourites (never archived).
    Favourites,
}

impl HistoryKind {
    /// The SQL condition on the marks row `m`.
    fn condition(self) -> &'static str {
        match self {
            Self::Active => "m.archived_at IS NULL",
            Self::Archived => "m.archived_at IS NOT NULL",
            Self::Favourites => "m.favourite = 1",
        }
    }
}

/// A job's cached detail-page data, reused instead of re-fetching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedDetail {
    /// Full description.
    pub description: String,
    /// Raw salary JSON, if one was found.
    pub salary_json: Option<String>,
}

/// A job collected by a run, with everything a rescore needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunJob {
    /// Job id.
    pub job_id: String,
    /// New in that run.
    pub is_new: bool,
    /// Region of the source.
    pub region: String,
    /// Location text.
    pub geo: String,
    /// Source key.
    pub site: String,
    /// URL.
    pub url: String,
    /// Title.
    pub title: String,
    /// Company.
    pub company: String,
    /// Listing details.
    pub details: String,
    /// Cached description, if any.
    pub description: Option<String>,
    /// Raw salary JSON, if any.
    pub salary_json: Option<String>,
    /// First time seen.
    pub first_seen: String,
}

impl Store {
    /// Every job ever shown and not archived, each with its latest shown
    /// result, grouped by the run that first showed it: newest run first,
    /// best score first within a run.
    pub fn history(&self) -> Result<Vec<HistoryRow>, StoreError> {
        self.history_of(HistoryKind::Active)
    }

    /// The archived jobs, in the [`Store::history`] shape and order.
    pub fn archive(&self) -> Result<Vec<HistoryRow>, StoreError> {
        self.history_of(HistoryKind::Archived)
    }

    /// The favourite jobs, in the [`Store::history`] shape and order.
    pub fn favourites(&self) -> Result<Vec<HistoryRow>, StoreError> {
        self.history_of(HistoryKind::Favourites)
    }

    /// The history-shaped list of `kind`.
    fn history_of(&self, kind: HistoryKind) -> Result<Vec<HistoryRow>, StoreError> {
        let latest = self.latest_done_run()?.unwrap_or(0);
        let mut stmt = self.conn.prepare(&format!(
            "WITH s AS (SELECT job_id, max(run_id) AS last_run, min(run_id) AS first_run,
                               count(*) AS times
                        FROM results WHERE shown = 1 GROUP BY job_id)
             SELECT {RESULT_JOB_COLS}, s.times,
                    EXISTS(SELECT 1 FROM results y WHERE y.run_id = ?1 AND y.job_id = r.job_id),
                    s.first_run, f.started
             FROM s JOIN results r ON r.run_id = s.last_run AND r.job_id = s.job_id
                    JOIN jobs j ON j.id = r.job_id
                    {MARKS_JOIN}
                    LEFT JOIN runs f ON f.id = s.first_run
             WHERE {}
             ORDER BY s.first_run DESC, r.score DESC",
            kind.condition()
        ))?;
        let rows = stmt.query_map([latest], |r| {
            Ok(HistoryRow {
                latest: result_with_job(r)?,
                times_matched: r.get(RESULT_JOB_LEN)?,
                in_latest: r.get(RESULT_JOB_LEN + 1)?,
                first_run: r.get(RESULT_JOB_LEN + 2)?,
                first_run_started: r.get::<_, Option<String>>(RESULT_JOB_LEN + 3)?.unwrap_or_default(),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Every stored job id with its first-seen time (the `seen` map for
    /// `is_new` / `recent`).
    pub fn known_jobs(&self) -> Result<HashMap<String, String>, StoreError> {
        let mut stmt = self.conn.prepare("SELECT id, first_seen FROM jobs")?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get(0)?, r.get::<_, Option<String>>(1)?.unwrap_or_default()))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Cached descriptions (and raw salaries) by job id: detail pages already
    /// fetched are not fetched again.
    pub fn cached_details(&self) -> Result<HashMap<String, CachedDetail>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, description, salary_json FROM jobs WHERE description IS NOT NULL")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                CachedDetail {
                    description: r.get(1)?,
                    salary_json: r.get(2)?,
                },
            ))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Every job a run collected (shown or not), for a rescore.
    pub fn run_jobs(&self, run_id: i64) -> Result<Vec<RunJob>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT r.job_id, r.is_new, r.region, r.geo, j.site, j.url, j.title, j.company, j.details,
                    j.description, j.salary_json, j.first_seen
             FROM results r JOIN jobs j ON j.id = r.job_id WHERE r.run_id = ?1
             ORDER BY r.rowid",
        )?;
        let rows = stmt.query_map([run_id], |r| {
            let text =
                |i: usize| -> rusqlite::Result<String> { Ok(r.get::<_, Option<String>>(i)?.unwrap_or_default()) };
            Ok(RunJob {
                job_id: r.get(0)?,
                is_new: r.get::<_, Option<bool>>(1)?.unwrap_or(false),
                region: text(2)?,
                geo: text(3)?,
                site: text(4)?,
                url: text(5)?,
                title: text(6)?,
                company: text(7)?,
                details: text(8)?,
                description: r.get(9)?,
                salary_json: r.get(10)?,
                first_seen: text(11)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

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
                    (SELECT count(*) FROM runs WHERE status = 'done'),
                    (SELECT count(*) FROM marks WHERE favourite = 1),
                    (SELECT count(*) FROM marks WHERE status = 'applied'),
                    (SELECT count(*) FROM marks WHERE status = 'rejected'),
                    (SELECT count(*) FROM marks WHERE archived_at IS NOT NULL)",
            [],
            |r| {
                Ok(Totals {
                    jobs_total: r.get(0)?,
                    matched_total: r.get(1)?,
                    runs_total: r.get(2)?,
                    favourites: r.get(3)?,
                    applied: r.get(4)?,
                    rejected: r.get(5)?,
                    archived: r.get(6)?,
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

    /// The newest run with status `done`, if any.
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

    /// The shown results of a run with their jobs, new first, then best score.
    pub fn run_results(&self, run_id: i64) -> Result<Vec<ResultWithJob>, StoreError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {RESULT_JOB_COLS} FROM results r JOIN jobs j ON j.id = r.job_id {MARKS_JOIN}
             WHERE r.run_id = ?1 AND r.shown = 1
             ORDER BY r.is_new DESC, r.score DESC"
        ))?;
        let rows = stmt.query_map(params![run_id], result_with_job)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Every result of a run, shown or hidden, best score first (the CSV
    /// report, spec §10).
    pub fn run_all_results(&self, run_id: i64) -> Result<Vec<ResultWithJob>, StoreError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {RESULT_JOB_COLS} FROM results r JOIN jobs j ON j.id = r.job_id {MARKS_JOIN}
             WHERE r.run_id = ?1 ORDER BY r.score DESC, r.rowid"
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
        let all: Vec<String> = store
            .run_all_results(run)
            .unwrap()
            .into_iter()
            .map(|r| r.result.job_id)
            .collect();
        assert_eq!(all, ["a:4", "a:1", "a:3", "a:2"], "hidden ones too, best score first");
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
                runs_total: 2,
                ..Totals::default()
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

    /// History: one row per job ever shown, from its latest shown run, with
    /// the match count, presence in the latest done run and first shown run.
    #[test]
    fn history_aggregation() {
        let (_dir, mut store) = store();
        add_jobs(&mut store, &["a:1", "a:2", "a:3", "a:4"], "t0");
        // Run 1: a:1 shown (0.6), a:2 shown (0.7), a:3 hidden.
        add_run(
            &mut store,
            "t1",
            RunStatus::Done,
            &[
                ("a:1", 0.6, true, true),
                ("a:2", 0.7, true, true),
                ("a:3", 0.9, false, true),
            ],
        );
        // Run 2: a:1 shown again (0.8), a:2 hidden this time, a:4 hidden.
        let r2 = add_run(
            &mut store,
            "t2",
            RunStatus::Done,
            &[
                ("a:1", 0.8, true, false),
                ("a:2", 0.4, false, false),
                ("a:4", 0.1, false, true),
            ],
        );
        // An interrupted run does not count as "latest".
        add_run(&mut store, "t3", RunStatus::Interrupted, &[("a:3", 0.9, false, false)]);

        let h = store.history().unwrap();
        let view: Vec<(&str, i64, f64, i64, bool, i64)> = h
            .iter()
            .map(|r| {
                (
                    r.latest.result.job_id.as_str(),
                    r.latest.result.run_id,
                    r.latest.result.score,
                    r.times_matched,
                    r.in_latest,
                    r.first_run,
                )
            })
            .collect();
        assert_eq!(
            view,
            vec![
                ("a:1", r2, 0.8, 2, true, 1), // latest shown result is run 2, first shown in run 1
                ("a:2", 1, 0.7, 1, true, 1),  // shown only in run 1; collected (hidden) in run 2
            ]
        );
        assert_eq!(h[0].latest.job.title, "a:1");
        assert_eq!(h[0].first_run_started, "t1");
    }

    /// History groups: newest first-shown run first, best score first inside a run.
    #[test]
    fn history_grouped_by_first_run() {
        let (_dir, mut store) = store();
        add_jobs(&mut store, &["a:1", "a:2", "a:3", "a:4"], "t0");
        add_run(
            &mut store,
            "t1",
            RunStatus::Done,
            &[("a:1", 0.9, true, true), ("a:2", 0.2, true, true)],
        );
        let r2 = add_run(
            &mut store,
            "t2",
            RunStatus::Done,
            &[
                ("a:1", 0.9, true, false),
                ("a:3", 0.3, true, true),
                ("a:4", 0.5, true, true),
            ],
        );
        let h = store.history().unwrap();
        let order: Vec<(&str, i64)> = h
            .iter()
            .map(|r| (r.latest.result.job_id.as_str(), r.first_run))
            .collect();
        assert_eq!(order, vec![("a:4", r2), ("a:3", r2), ("a:1", 1), ("a:2", 1)]);
    }

    /// Known ids with first_seen; cached details only for jobs with a description.
    #[test]
    fn known_and_cached() {
        let (_dir, mut store) = store();
        add_jobs(&mut store, &["a:1"], "2026-12-01T08:00:00");
        let with_desc = JobRow {
            id: "a:2",
            site: "cvbankas",
            description: Some("Full text"),
            salary_json: Some("[1,2]"),
            ..Default::default()
        };
        store.upsert_jobs(&[with_desc], "2026-12-02T08:00:00").unwrap();

        let known = store.known_jobs().unwrap();
        assert_eq!(known.len(), 2);
        assert_eq!(known["a:1"], "2026-12-01T08:00:00");
        let cached = store.cached_details().unwrap();
        assert_eq!(cached.len(), 1);
        assert_eq!(
            cached["a:2"],
            CachedDetail {
                description: "Full text".into(),
                salary_json: Some("[1,2]".into())
            }
        );
    }

    /// A run's jobs, shown or not, with the job and result fields a rescore needs.
    #[test]
    fn jobs_of_a_run() {
        let (_dir, mut store) = store();
        add_jobs(&mut store, &["a:1", "a:2", "a:3"], "t0");
        let run = add_run(
            &mut store,
            "t1",
            RunStatus::Done,
            &[("a:2", 0.9, true, true), ("a:1", 0.1, false, false)],
        );
        let jobs = store.run_jobs(run).unwrap();
        let ids: Vec<(&str, bool)> = jobs.iter().map(|j| (j.job_id.as_str(), j.is_new)).collect();
        assert_eq!(ids, vec![("a:2", true), ("a:1", false)]);
        assert_eq!(jobs[0].site, "cvbankas");
        assert_eq!(jobs[0].region, "lt");
        assert_eq!(jobs[0].first_seen, "t0");
        assert_eq!(jobs[0].description, None);
        assert!(store.run_jobs(run + 5).unwrap().is_empty());
    }
}
