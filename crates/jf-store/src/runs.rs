//! The `runs` table (spec §2.3, plan task 2.4): scan history.

use crate::{Store, StoreError};
use rusqlite::params;

/// A run's lifecycle state, stored as its [`as_str`](RunStatus::as_str).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    /// The scan is in progress (or its process died; see
    /// [`Store::mark_interrupted`]).
    Running,
    /// The scan finished and saved its results.
    Done,
    /// The scan never finished (found `running` at startup).
    Interrupted,
}

impl RunStatus {
    /// The stored value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Done => "done",
            Self::Interrupted => "interrupted",
        }
    }
}

/// Everything a finished scan saves (see [`Store::save_run`]).
#[derive(Debug, Clone, Copy)]
pub struct RunSave<'a> {
    /// The run being finished.
    pub run_id: i64,
    /// Finish time; also the jobs' `last_seen` (stored format).
    pub finished: &'a str,
    /// Every collected job.
    pub jobs: &'a [crate::jobs::JobRow<'a>],
    /// One result row per collected job.
    pub results: &'a [crate::results::ResultRow<'a>],
    /// Run stats JSON.
    pub stats_json: &'a str,
    /// Per-source status JSON.
    pub sources_json: &'a str,
}

impl Store {
    /// Start a run: a `running` row with its start time and regions (`lt,eu`,
    /// or `rescore`). Returns the new run id.
    pub fn create_run(&mut self, started: &str, regions: &str) -> Result<i64, StoreError> {
        self.conn.execute(
            "INSERT INTO runs(started, regions, status) VALUES (?1, ?2, ?3)",
            params![started, regions, RunStatus::Running.as_str()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Finish a run: end time, final status, stats and per-source status (both
    /// JSON). Returns `false` if no run has this id.
    pub fn finish_run(
        &mut self,
        id: i64,
        finished: &str,
        status: RunStatus,
        stats_json: &str,
        sources_json: &str,
    ) -> Result<bool, StoreError> {
        let n = self.conn.execute(
            "UPDATE runs SET finished = ?1, status = ?2, stats = ?3, sources = ?4 WHERE id = ?5",
            params![finished, status.as_str(), stats_json, sources_json, id],
        )?;
        Ok(n > 0)
    }

    /// Save a finished scan in **one** transaction (spec §5 step 8): upsert
    /// its jobs, write its result rows and mark the run `done` with stats and
    /// per-source status. All or nothing.
    pub fn save_run(&mut self, save: &RunSave<'_>) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        crate::jobs::upsert_jobs_on(&tx, save.jobs, save.finished)?;
        crate::results::insert_results_on(&tx, save.run_id, save.results)?;
        let n = tx.execute(
            "UPDATE runs SET finished = ?1, status = ?2, stats = ?3, sources = ?4 WHERE id = ?5",
            params![
                save.finished,
                RunStatus::Done.as_str(),
                save.stats_json,
                save.sources_json,
                save.run_id
            ],
        )?;
        if n == 0 {
            return Err(StoreError::NoSuchRun(save.run_id));
        }
        tx.commit()?;
        Ok(())
    }

    /// Mark every `running` run as `interrupted` (spec §2.3, at app start).
    /// Call it only while holding the scan lock, so a scan running in another
    /// process is never marked (plan: "Startup interrupted fix-up"). Returns
    /// how many were marked.
    pub fn mark_interrupted(&mut self) -> Result<usize, StoreError> {
        Ok(self.conn.execute(
            "UPDATE runs SET status = ?1 WHERE status = ?2",
            params![RunStatus::Interrupted.as_str(), RunStatus::Running.as_str()],
        )?)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// One run row: (started, finished, regions, status, stats, sources).
    type Row = (String, Option<String>, String, String, Option<String>, Option<String>);

    /// Read one run row.
    fn get(store: &Store, id: i64) -> Row {
        store
            .conn
            .query_row(
                "SELECT started, finished, regions, status, stats, sources FROM runs WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .unwrap()
    }

    /// A temp store.
    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("jobs.db")).unwrap();
        (dir, store)
    }

    /// Create → running; finish → done with stats and sources; unknown id.
    #[test]
    fn create_and_finish() {
        let (_dir, mut store) = store();
        let id = store.create_run("2026-12-07T09:00:00", "lt,eu").unwrap();
        assert_eq!(id, 1);
        assert_eq!(
            get(&store, id),
            (
                "2026-12-07T09:00:00".into(),
                None,
                "lt,eu".into(),
                "running".into(),
                None,
                None
            )
        );

        let ok = store
            .finish_run(
                id,
                "2026-12-07T09:20:00",
                RunStatus::Done,
                r#"{"shown":3}"#,
                r#"{"cvbankas":{}}"#,
            )
            .unwrap();
        assert!(ok);
        assert_eq!(
            get(&store, id),
            (
                "2026-12-07T09:00:00".into(),
                Some("2026-12-07T09:20:00".into()),
                "lt,eu".into(),
                "done".into(),
                Some(r#"{"shown":3}"#.into()),
                Some(r#"{"cvbankas":{}}"#.into()),
            )
        );
        assert!(!store.finish_run(99, "x", RunStatus::Done, "{}", "{}").unwrap());
        assert_eq!(store.create_run("2026-12-07T10:00:00", "rescore").unwrap(), 2);
    }

    /// Only `running` runs become `interrupted`; finished runs are untouched.
    #[test]
    fn interrupted_marking() {
        let (_dir, mut store) = store();
        let done = store.create_run("t1", "lt").unwrap();
        store.finish_run(done, "t2", RunStatus::Done, "{}", "{}").unwrap();
        let a = store.create_run("t3", "lt").unwrap();
        let b = store.create_run("t4", "eu").unwrap();

        assert_eq!(store.mark_interrupted().unwrap(), 2);
        assert_eq!(get(&store, done).3, "done");
        assert_eq!(get(&store, a).3, "interrupted");
        assert_eq!(get(&store, b).3, "interrupted");
        assert_eq!(get(&store, a).1, None, "no end time is invented");
        assert_eq!(store.mark_interrupted().unwrap(), 0);
        assert_eq!(RunStatus::Interrupted.as_str(), "interrupted");
    }

    /// Rows in a table.
    fn count(store: &Store, table: &str) -> i64 {
        store
            .conn
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }

    /// `save_run` writes jobs, results and the done run together; a missing
    /// run rolls everything back.
    #[test]
    fn save_run_is_one_transaction() {
        use crate::jobs::JobRow;
        use crate::results::ResultRow;
        let (_dir, mut store) = store();
        let id = store.create_run("2026-12-08T09:00:00", "lt,eu").unwrap();
        let jobs = [JobRow {
            id: "a:1",
            site: "a",
            url: "https://a.lt/1",
            title: "PM",
            ..Default::default()
        }];
        let results = [ResultRow {
            job_id: "a:1",
            region: "lt",
            analysis_json: "{}",
            ..Default::default()
        }];
        let save = RunSave {
            run_id: id,
            finished: "2026-12-08T09:05:00",
            jobs: &jobs,
            results: &results,
            stats_json: r#"{"raw":1}"#,
            sources_json: "[]",
        };
        store.save_run(&save).unwrap();
        let row = get(&store, id);
        assert_eq!(row.3, "done");
        assert_eq!(row.1.as_deref(), Some("2026-12-08T09:05:00"));
        assert_eq!((count(&store, "jobs"), count(&store, "results")), (1, 1));

        let bad = RunSave {
            run_id: 99,
            jobs: &[JobRow {
                id: "b:2",
                site: "b",
                ..Default::default()
            }],
            ..save
        };
        assert_eq!(store.save_run(&bad).unwrap_err().code(), "DB_NO_RUN");
        assert_eq!(count(&store, "jobs"), 1, "rolled back");
    }
}
