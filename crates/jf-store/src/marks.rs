//! The user's own marks on jobs (spec §2.3 `marks`, §11.4; D63): favourite,
//! status (applied / rejected), and the archive of old ads.

use crate::time::to_iso;
use crate::{Store, StoreError};
use chrono::{Duration, NaiveDateTime};
use rusqlite::{Connection, params};

/// Days after which a job ad in the history moves to the archive (spec §11.4).
pub const ARCHIVE_AFTER_DAYS: i64 = 90;

/// The archive cutoff for local time `now`: [`ARCHIVE_AFTER_DAYS`] earlier,
/// as a stored timestamp.
pub fn archive_cutoff(now: NaiveDateTime) -> String {
    to_iso(now - Duration::days(ARCHIVE_AFTER_DAYS))
}

/// The user's status for a job: for their own record and the stats cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobStatus {
    /// The user applied.
    Applied,
    /// The user rejected the ad (or was rejected).
    Rejected,
}

impl JobStatus {
    /// The stored English key.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Applied => "applied",
            Self::Rejected => "rejected",
        }
    }

    /// Parse a stored key; `None` for anything else.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "applied" => Some(Self::Applied),
            "rejected" => Some(Self::Rejected),
            _ => None,
        }
    }
}

/// Fail with [`StoreError::NoSuchJob`] unless the job exists.
fn require_job(conn: &Connection, job_id: &str) -> Result<(), StoreError> {
    let found: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM jobs WHERE id = ?1)", [job_id], |r| {
        r.get(0)
    })?;
    if found {
        Ok(())
    } else {
        Err(StoreError::NoSuchJob(job_id.to_string()))
    }
}

/// Remove marks rows that no longer mark anything.
fn drop_empty_marks(conn: &Connection) -> Result<(), StoreError> {
    conn.execute(
        "DELETE FROM marks WHERE favourite = 0 AND status IS NULL AND archived_at IS NULL",
        [],
    )?;
    Ok(())
}

impl Store {
    /// Mark or unmark a job as favourite. A favourite is never archived:
    /// marking an archived job brings it back to the history.
    pub fn set_favourite(&mut self, job_id: &str, on: bool) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        require_job(&tx, job_id)?;
        tx.execute(
            "INSERT INTO marks(job_id, favourite) VALUES (?1, ?2)
             ON CONFLICT(job_id) DO UPDATE SET favourite = excluded.favourite,
                 archived_at = CASE WHEN excluded.favourite = 1 THEN NULL ELSE marks.archived_at END",
            params![job_id, on],
        )?;
        drop_empty_marks(&tx)?;
        tx.commit()?;
        Ok(())
    }

    /// Set (with the time `now`) or clear a job's status.
    pub fn set_status(&mut self, job_id: &str, status: Option<JobStatus>, now: &str) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        require_job(&tx, job_id)?;
        let key = status.map(JobStatus::as_str);
        let at = status.map(|_| now);
        tx.execute(
            "INSERT INTO marks(job_id, status, status_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(job_id) DO UPDATE SET status = excluded.status, status_at = excluded.status_at",
            params![job_id, key, at],
        )?;
        drop_empty_marks(&tx)?;
        tx.commit()?;
        Ok(())
    }

    /// Archive (at `now`) every job of the history first seen before
    /// `cutoff` (both stored timestamps), except favourites and jobs already
    /// archived. Returns how many were archived.
    pub fn archive_old(&mut self, cutoff: &str, now: &str) -> Result<usize, StoreError> {
        let n = self.conn.execute(
            "INSERT INTO marks(job_id, archived_at)
             SELECT j.id, ?2 FROM jobs j
             WHERE j.first_seen <> '' AND j.first_seen < ?1
               AND EXISTS(SELECT 1 FROM results r WHERE r.job_id = j.id AND r.shown = 1)
             ON CONFLICT(job_id) DO UPDATE SET archived_at = excluded.archived_at
             WHERE marks.archived_at IS NULL AND marks.favourite = 0",
            params![cutoff, now],
        )?;
        Ok(n)
    }

    /// Archive what is due at local time `now` ([`archive_cutoff`]).
    pub fn archive_due(&mut self, now: NaiveDateTime) -> Result<usize, StoreError> {
        self.archive_old(&archive_cutoff(now), &to_iso(now))
    }

    /// Delete the archived jobs for good: their results, the jobs and their
    /// marks, in one transaction. Returns how many jobs were deleted.
    pub fn clear_archive(&mut self) -> Result<usize, StoreError> {
        let tx = self.conn.transaction()?;
        let archived = "SELECT job_id FROM marks WHERE archived_at IS NOT NULL";
        tx.execute(&format!("DELETE FROM results WHERE job_id IN ({archived})"), [])?;
        let n = tx.execute(&format!("DELETE FROM jobs WHERE id IN ({archived})"), [])?;
        tx.execute("DELETE FROM marks WHERE archived_at IS NOT NULL", [])?;
        tx.commit()?;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::queries::tests::{add_jobs, add_run, store};
    use crate::runs::RunStatus;

    /// Ids of a history-shaped list.
    fn ids(rows: &[crate::queries::HistoryRow]) -> Vec<String> {
        rows.iter().map(|r| r.latest.result.job_id.clone()).collect()
    }

    #[test]
    fn cutoff_is_90_days_back() {
        let now = crate::time::from_iso("2026-12-11T10:30:00").unwrap();
        assert_eq!(archive_cutoff(now), "2026-09-12T10:30:00");
    }

    #[test]
    fn status_keys() {
        for s in [JobStatus::Applied, JobStatus::Rejected] {
            assert_eq!(JobStatus::parse(s.as_str()), Some(s));
        }
        assert_eq!(JobStatus::parse("Applied"), None);
        assert_eq!(JobStatus::parse(""), None);
    }

    /// Favourite and status show on result rows and in the totals; clearing
    /// both removes the marks row; unknown jobs are refused.
    #[test]
    fn favourite_and_status() {
        let (_dir, mut store) = store();
        add_jobs(&mut store, &["a:1", "a:2"], "2026-12-01T08:00:00");
        let run = add_run(
            &mut store,
            "t1",
            RunStatus::Done,
            &[("a:1", 0.9, true, true), ("a:2", 0.8, true, true)],
        );
        store.set_favourite("a:1", true).unwrap();
        store
            .set_status("a:1", Some(JobStatus::Applied), "2026-12-02T09:00:00")
            .unwrap();
        store
            .set_status("a:2", Some(JobStatus::Rejected), "2026-12-02T09:00:00")
            .unwrap();
        let rows = store.run_results(run).unwrap();
        let a1 = &rows[0].job;
        assert!(a1.favourite);
        assert_eq!(a1.status, "applied");
        assert_eq!(rows[1].job.status, "rejected");
        assert!(!rows[1].job.favourite);
        let t = store.summary().unwrap().totals;
        assert_eq!((t.favourites, t.applied, t.rejected, t.archived), (1, 1, 1, 0));
        assert_eq!(ids(&store.favourites().unwrap()), ["a:1"]);

        // Change and clear.
        store.set_status("a:1", Some(JobStatus::Rejected), "t").unwrap();
        store.set_status("a:2", None, "t").unwrap();
        store.set_favourite("a:1", false).unwrap();
        store.set_status("a:1", None, "t").unwrap();
        let left: i64 = store
            .conn
            .query_row("SELECT count(*) FROM marks", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
        assert!(store.favourites().unwrap().is_empty());

        let err = store.set_favourite("nope:1", true).unwrap_err();
        assert_eq!(err.code(), "DB_NO_JOB");
        assert!(store.set_status("nope:1", None, "t").is_err());
    }

    /// Old history jobs move to the archive (not favourites, not jobs never
    /// shown, not recent ones); favouriting restores one; clearing deletes
    /// the archived jobs with their results and marks.
    #[test]
    fn archive_and_clear() {
        let (_dir, mut store) = store();
        add_jobs(&mut store, &["old:1", "old:2", "old:3", "old:4"], "2026-08-01T08:00:00");
        add_jobs(&mut store, &["new:1"], "2026-12-01T08:00:00");
        add_run(
            &mut store,
            "2026-12-01T08:00:00",
            RunStatus::Done,
            &[
                ("old:1", 0.9, true, false),
                ("old:2", 0.8, true, false),
                ("old:3", 0.7, true, false),
                ("old:4", 0.6, false, false),
                ("new:1", 0.5, true, true),
            ],
        );
        store.set_favourite("old:2", true).unwrap();
        store.set_status("old:3", Some(JobStatus::Applied), "t").unwrap();

        let cutoff = "2026-09-02T08:00:00";
        assert_eq!(store.archive_old(cutoff, "2026-12-01T09:00:00").unwrap(), 2);
        assert_eq!(
            store.archive_old(cutoff, "2026-12-02T09:00:00").unwrap(),
            0,
            "already archived"
        );
        assert_eq!(ids(&store.history().unwrap()), ["old:2", "new:1"]);
        let archive = store.archive().unwrap();
        assert_eq!(ids(&archive), ["old:1", "old:3"]);
        assert_eq!(archive[0].latest.job.archived_at, "2026-12-01T09:00:00");
        assert_eq!(archive[1].latest.job.status, "applied", "status kept in the archive");
        assert_eq!(store.summary().unwrap().totals.archived, 2);

        // Favouriting an archived job restores it; unfavouriting lets the
        // next pass archive it again.
        store.set_favourite("old:1", true).unwrap();
        assert_eq!(ids(&store.archive().unwrap()), ["old:3"]);
        store.set_favourite("old:1", false).unwrap();
        assert_eq!(store.archive_old(cutoff, "t").unwrap(), 1);
        let later = crate::time::from_iso("2026-12-20T08:00:00").unwrap();
        assert_eq!(store.archive_due(later).unwrap(), 0, "nothing else is due");

        assert_eq!(store.clear_archive().unwrap(), 2);
        assert!(store.archive().unwrap().is_empty());
        assert_eq!(store.known_jobs().unwrap().len(), 3, "old:2, old:4, new:1 remain");
        let results: i64 = store
            .conn
            .query_row(
                "SELECT count(*) FROM results WHERE job_id IN ('old:1', 'old:3')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(results, 0);
        let t = store.summary().unwrap().totals;
        assert_eq!((t.archived, t.applied, t.favourites), (0, 0, 1));
        assert_eq!(store.clear_archive().unwrap(), 0);
    }
}
