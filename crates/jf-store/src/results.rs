//! The `results` table (spec §2.3, plan task 2.5): one row per run × job.

use crate::{Store, StoreError};
use rusqlite::{Connection, params};

/// One evaluated job of a run, to store.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ResultRow<'a> {
    /// The job's id (`jobs.id`).
    pub job_id: &'a str,
    /// TOPSIS score (stored rounded to 4 decimals; 0 if never scored).
    pub score: f64,
    /// Fit (stored rounded to 4 decimals).
    pub fit: f64,
    /// Monthly gross salary low bound, EUR, if known.
    pub sal_lo: Option<u32>,
    /// Monthly gross salary high bound, EUR, if known.
    pub sal_hi: Option<u32>,
    /// Whether the salary was converted from net, if a salary is known.
    pub sal_net: Option<bool>,
    /// Shown in this run.
    pub shown: bool,
    /// Never seen before this run.
    pub is_new: bool,
    /// Why it is hidden (stored English text), if hidden.
    pub drop_reason: Option<&'a str>,
    /// Region of the source (`lt` / `eu`).
    pub region: &'a str,
    /// Location text of the source.
    pub geo: &'a str,
    /// Analysis JSON (`matched`, `missing`, `flags`, `custom`, `role`, `skills`,
    /// `lang`, `sen`).
    pub analysis_json: &'a str,
}

/// Round to 4 decimals, as the old app stored scores.
fn round4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

/// Insert (or replace) result rows of `run_id` on an open connection or
/// transaction; the caller owns the transaction.
pub(crate) fn insert_results_on(conn: &Connection, run_id: i64, rows: &[ResultRow<'_>]) -> Result<(), StoreError> {
    let mut stmt = conn.prepare(
        "INSERT OR REPLACE INTO results(run_id, job_id, score, fit, sal_lo, sal_hi, sal_net,
                                        shown, is_new, drop_reason, region, geo, analysis)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
    )?;
    for r in rows {
        stmt.execute(params![
            run_id,
            r.job_id,
            round4(r.score),
            round4(r.fit),
            r.sal_lo,
            r.sal_hi,
            r.sal_net,
            r.shown,
            r.is_new,
            r.drop_reason,
            r.region,
            r.geo,
            r.analysis_json,
        ])?;
    }
    Ok(())
}

impl Store {
    /// Store all result rows of a run in one transaction (all or nothing).
    pub fn insert_results(&mut self, run_id: i64, rows: &[ResultRow<'_>]) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        insert_results_on(&tx, run_id, rows)?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// A temp store.
    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("jobs.db")).unwrap();
        (dir, store)
    }

    /// Count rows of a run.
    fn count(store: &Store, run_id: i64) -> i64 {
        store
            .conn
            .query_row("SELECT count(*) FROM results WHERE run_id = ?1", [run_id], |r| r.get(0))
            .unwrap()
    }

    /// Rows round-trip with rounding, booleans as 0/1 and NULLs for unknowns.
    #[test]
    fn insert_and_read_back() {
        let (_dir, mut store) = store();
        let shown = ResultRow {
            job_id: "cvbankas:1",
            score: 0.723_456_7,
            fit: 0.666_666_6,
            sal_lo: Some(3300),
            sal_hi: Some(4290),
            sal_net: Some(true),
            shown: true,
            is_new: true,
            region: "lt",
            analysis_json: r#"{"flags":[]}"#,
            ..Default::default()
        };
        let hidden = ResultRow {
            job_id: "jobicy:9",
            drop_reason: Some("remote only for: USA"),
            region: "eu",
            geo: "USA",
            analysis_json: "{}",
            ..Default::default()
        };
        store.insert_results(1, &[shown, hidden]).unwrap();
        assert_eq!(count(&store, 1), 2);

        type Row = (
            f64,
            f64,
            Option<i64>,
            Option<i64>,
            Option<i64>,
            i64,
            i64,
            Option<String>,
            String,
            String,
            String,
        );
        let get = |id: &str| -> Row {
            store
                .conn
                .query_row(
                    "SELECT score, fit, sal_lo, sal_hi, sal_net, shown, is_new, drop_reason, region, geo,
                            analysis FROM results WHERE run_id = 1 AND job_id = ?1",
                    [id],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                            r.get(6)?,
                            r.get(7)?,
                            r.get(8)?,
                            r.get(9)?,
                            r.get(10)?,
                        ))
                    },
                )
                .unwrap()
        };
        assert_eq!(
            get("cvbankas:1"),
            (
                0.7235,
                0.6667,
                Some(3300),
                Some(4290),
                Some(1),
                1,
                1,
                None,
                "lt".into(),
                "".into(),
                r#"{"flags":[]}"#.into()
            )
        );
        assert_eq!(
            get("jobicy:9"),
            (
                0.0,
                0.0,
                None,
                None,
                None,
                0,
                0,
                Some("remote only for: USA".into()),
                "eu".into(),
                "USA".into(),
                "{}".into()
            )
        );
    }

    /// The bulk insert is atomic: a failing row leaves nothing behind. The
    /// same job twice in one run replaces (old `INSERT OR REPLACE`).
    #[test]
    fn bulk_insert_is_atomic() {
        let (_dir, mut store) = store();
        let row = |id| ResultRow {
            job_id: id,
            region: "lt",
            analysis_json: "{}",
            ..Default::default()
        };
        store.insert_results(5, &[row("a:1"), row("a:1")]).unwrap();
        assert_eq!(count(&store, 5), 1);

        // Make the second insert fail mid-batch with a trigger.
        store
            .conn
            .execute_batch(
                "CREATE TRIGGER no_bad BEFORE INSERT ON results WHEN NEW.job_id = 'bad'
                 BEGIN SELECT RAISE(ABORT, 'bad row'); END;",
            )
            .unwrap();
        let err = store.insert_results(6, &[row("a:1"), row("a:2"), row("bad")]);
        assert!(err.is_err());
        assert_eq!(count(&store, 6), 0);
    }
}
