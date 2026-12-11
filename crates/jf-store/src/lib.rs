//! # jf-store
//!
//! SQLite persistence (spec §2.3): `jobs.db` in WAL mode, a migration runner
//! keyed on `PRAGMA user_version` (additive schema changes only) and the
//! repositories for jobs, runs and results.

pub mod jobs;
pub mod marks;
pub mod queries;
pub mod results;
pub mod runs;
pub mod time;

use rusqlite::{Connection, OpenFlags};
use std::path::Path;
use std::time::Duration;

/// How long a statement waits for a lock held by another connection (e.g. a
/// scheduled scan in another process) before failing with `SQLITE_BUSY`.
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

/// Schema v1 (spec §2.3), column for column.
///
/// - `jobs`: one row per job ever seen; `salary_json` is the raw salary tuple,
///   `description` the cached full text (≤ 12 000 chars).
/// - `runs`: scan history; `regions` like `lt,eu` or `rescore`; `status`
///   `running` | `done` | `interrupted`; `stats`/`sources` are JSON.
/// - `results`: one row per run × job; `analysis` is JSON.
const SCHEMA_V1: &str = "
CREATE TABLE jobs(
    id TEXT PRIMARY KEY,
    site TEXT,
    url TEXT,
    title TEXT,
    company TEXT,
    details TEXT,
    first_seen TEXT,
    last_seen TEXT,
    description TEXT,
    salary_json TEXT,
    fetched_at TEXT
);
CREATE TABLE runs(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    started TEXT,
    finished TEXT,
    regions TEXT,
    status TEXT,
    stats TEXT,
    sources TEXT
);
CREATE TABLE results(
    run_id INTEGER,
    job_id TEXT,
    score REAL,
    fit REAL,
    sal_lo INTEGER,
    sal_hi INTEGER,
    sal_net INTEGER,
    shown INTEGER,
    is_new INTEGER,
    drop_reason TEXT,
    region TEXT,
    geo TEXT,
    analysis TEXT,
    PRIMARY KEY(run_id, job_id)
);
CREATE INDEX ix_results_job ON results(job_id);
";

/// Schema v2 (plan 12.2, D60): a partial index over shown results, so the
/// all-time match count and Full history stay fast at 50k jobs / 500 runs.
const SCHEMA_V2: &str = "
CREATE INDEX ix_results_shown ON results(job_id, run_id) WHERE shown = 1;
";

/// Schema v3 (D63): the job's apply link, and the user's own marks per job
/// — favourite, status (`applied` / `rejected`, with its time) and when it
/// was archived (spec §2.3).
const SCHEMA_V3: &str = "
ALTER TABLE jobs ADD COLUMN apply_url TEXT;
CREATE TABLE marks(
    job_id TEXT PRIMARY KEY,
    favourite INTEGER NOT NULL DEFAULT 0,
    status TEXT,
    status_at TEXT,
    archived_at TEXT
);
";

/// Schema migrations, in order: entry `i` upgrades `user_version` `i` → `i + 1`.
/// Changes are **additive only** (new tables/columns with defaults; CLAUDE.md).
const MIGRATIONS: &[&str] = &[SCHEMA_V1, SCHEMA_V2, SCHEMA_V3];

/// Errors from the store.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// An SQLite error.
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// The database was written by a newer app version with a schema this
    /// build does not know.
    #[error("database schema version {found} is newer than this app supports ({supported})")]
    SchemaTooNew {
        /// `user_version` found in the file.
        found: u32,
        /// Highest version this build can migrate to.
        supported: u32,
    },
    /// No run has this id.
    #[error("no run with id {0}")]
    NoSuchRun(i64),
    /// No job has this id.
    #[error("no job with id {0}")]
    NoSuchJob(String),
}

impl StoreError {
    /// Stable error code for the UI.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Sqlite(_) => "DB_ERROR",
            Self::SchemaTooNew { .. } => "DB_TOO_NEW",
            Self::NoSuchRun(_) => "DB_NO_RUN",
            Self::NoSuchJob(_) => "DB_NO_JOB",
        }
    }
}

/// An open `jobs.db`: one connection, used from one thread at a time.
#[derive(Debug)]
pub struct Store {
    /// The SQLite connection.
    conn: Connection,
}

impl Store {
    /// Open (creating if needed) the database at `path`: WAL journal, busy
    /// timeout, then migrate to the current schema.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let conn =
            Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE)?;
        Self::init(conn, MIGRATIONS)
    }

    /// Configure a fresh connection and run `migrations` on it.
    fn init(conn: Connection, migrations: &[&str]) -> Result<Self, StoreError> {
        conn.busy_timeout(BUSY_TIMEOUT)?;
        // `journal_mode` returns the resulting mode as a row.
        conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        let mut store = Self { conn };
        store.migrate(migrations)?;
        Ok(store)
    }

    /// Apply every migration above the file's `user_version`, each in its own
    /// transaction together with the version bump.
    fn migrate(&mut self, migrations: &[&str]) -> Result<(), StoreError> {
        let supported = u32::try_from(migrations.len()).unwrap_or(u32::MAX);
        let found = self.user_version()?;
        if found > supported {
            return Err(StoreError::SchemaTooNew { found, supported });
        }
        for (version, sql) in (found..).zip(migrations.iter().skip(found as usize)) {
            let tx = self.conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", version + 1)?;
            tx.commit()?;
        }
        Ok(())
    }

    /// The schema version stored in the file (`PRAGMA user_version`).
    pub fn user_version(&self) -> Result<u32, StoreError> {
        Ok(self.conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
    }

    /// Close the connection explicitly, so the database files can be deleted
    /// right after (full reset; Windows refuses to delete open files). WAL
    /// side files are removed by SQLite when the last connection closes.
    pub fn close(self) -> Result<(), StoreError> {
        self.conn.close().map_err(|(_, e)| StoreError::Sqlite(e))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// Two test migrations: a table, then an additive column.
    const TEST_MIGRATIONS: &[&str] = &[
        "CREATE TABLE t(id INTEGER PRIMARY KEY);",
        "ALTER TABLE t ADD COLUMN name TEXT DEFAULT '';",
    ];

    /// Open a file DB with the given migrations.
    fn open_with(path: &Path, migrations: &[&str]) -> Result<Store, StoreError> {
        Store::init(Connection::open(path).unwrap(), migrations)
    }

    /// `open` creates the file in WAL mode with the busy timeout set.
    #[test]
    fn open_sets_wal_and_busy_timeout() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("jobs.db");
        let store = Store::open(&path).unwrap();
        assert!(path.exists());
        let mode: String = store.conn.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
        assert_eq!(mode, "wal");
        let timeout: i64 = store.conn.query_row("PRAGMA busy_timeout", [], |r| r.get(0)).unwrap();
        assert_eq!(timeout, 10_000);
        assert_eq!(store.user_version().unwrap(), MIGRATIONS.len() as u32);
    }

    /// Migrations run once, in order, and resume from the stored version.
    #[test]
    fn migrations_run_incrementally() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("jobs.db");

        let store = open_with(&path, &TEST_MIGRATIONS[..1]).unwrap();
        assert_eq!(store.user_version().unwrap(), 1);
        store.conn.execute("INSERT INTO t(id) VALUES (1)", []).unwrap();
        store.close().unwrap();

        // Re-open with one more migration: only the new one runs, data kept.
        let store = open_with(&path, TEST_MIGRATIONS).unwrap();
        assert_eq!(store.user_version().unwrap(), 2);
        let name: String = store
            .conn
            .query_row("SELECT name FROM t WHERE id = 1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(name, "");
        store.close().unwrap();

        // Re-open with the same list: nothing to do (a re-run would fail on
        // the duplicate table).
        let store = open_with(&path, TEST_MIGRATIONS).unwrap();
        assert_eq!(store.user_version().unwrap(), 2);
    }

    /// A failing migration rolls back together with its version bump.
    #[test]
    fn failed_migration_rolls_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("jobs.db");
        let bad = &[TEST_MIGRATIONS[0], "CREATE TABLE u(x); SYNTAX ERROR;"];
        let err = open_with(&path, bad).unwrap_err();
        assert_eq!(err.code(), "DB_ERROR");

        let conn = Connection::open(&path).unwrap();
        let version: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, 1);
        let u_exists: bool = conn
            .query_row("SELECT count(*) > 0 FROM sqlite_master WHERE name = 'u'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(!u_exists);
    }

    /// A file from a newer schema is refused, not touched.
    #[test]
    fn newer_schema_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("jobs.db");
        open_with(&path, TEST_MIGRATIONS).unwrap().close().unwrap();
        let err = open_with(&path, &TEST_MIGRATIONS[..1]).unwrap_err();
        assert!(matches!(err, StoreError::SchemaTooNew { found: 2, supported: 1 }));
        assert_eq!(err.code(), "DB_TOO_NEW");
    }

    /// After `close`, the database and its WAL side files can be deleted.
    #[test]
    fn close_releases_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("jobs.db");
        let store = open_with(&path, TEST_MIGRATIONS).unwrap();
        store.conn.execute("INSERT INTO t(id) VALUES (7)", []).unwrap();
        store.close().unwrap();
        std::fs::remove_file(&path).unwrap();
        let leftovers: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    /// Column names and declared types of a table, in order.
    fn columns(store: &Store, table: &str) -> Vec<(String, String)> {
        let mut stmt = store.conn.prepare(&format!("PRAGMA table_info({table})")).unwrap();
        stmt.query_map([], |r| Ok((r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    /// Spec §2.3 / plan acceptance: schema v1–v3 matches column for column, with
    /// the results PK and the job_id index.
    #[test]
    fn schema_v1_matches_spec() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("jobs.db")).unwrap();
        assert_eq!(store.user_version().unwrap(), 3);

        let t = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
        };
        assert_eq!(
            columns(&store, "jobs"),
            t(&[
                ("id", "TEXT"),
                ("site", "TEXT"),
                ("url", "TEXT"),
                ("title", "TEXT"),
                ("company", "TEXT"),
                ("details", "TEXT"),
                ("first_seen", "TEXT"),
                ("last_seen", "TEXT"),
                ("description", "TEXT"),
                ("salary_json", "TEXT"),
                ("fetched_at", "TEXT"),
                ("apply_url", "TEXT"),
            ])
        );
        assert_eq!(
            columns(&store, "marks"),
            t(&[
                ("job_id", "TEXT"),
                ("favourite", "INTEGER"),
                ("status", "TEXT"),
                ("status_at", "TEXT"),
                ("archived_at", "TEXT"),
            ])
        );
        assert_eq!(
            columns(&store, "runs"),
            t(&[
                ("id", "INTEGER"),
                ("started", "TEXT"),
                ("finished", "TEXT"),
                ("regions", "TEXT"),
                ("status", "TEXT"),
                ("stats", "TEXT"),
                ("sources", "TEXT"),
            ])
        );
        assert_eq!(
            columns(&store, "results"),
            t(&[
                ("run_id", "INTEGER"),
                ("job_id", "TEXT"),
                ("score", "REAL"),
                ("fit", "REAL"),
                ("sal_lo", "INTEGER"),
                ("sal_hi", "INTEGER"),
                ("sal_net", "INTEGER"),
                ("shown", "INTEGER"),
                ("is_new", "INTEGER"),
                ("drop_reason", "TEXT"),
                ("region", "TEXT"),
                ("geo", "TEXT"),
                ("analysis", "TEXT"),
            ])
        );

        // PK (run_id, job_id): a duplicate pair is rejected.
        let insert = "INSERT INTO results(run_id, job_id) VALUES (1, 'a:1')";
        store.conn.execute(insert, []).unwrap();
        assert!(store.conn.execute(insert, []).is_err());
        // Index on results.job_id.
        let ix: String = store
            .conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'index' AND name = 'ix_results_job'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(ix.contains("results(job_id)"));
        // v2: partial index over shown results (D60).
        let shown: String = store
            .conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'index' AND name = 'ix_results_shown'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(shown.contains("results(job_id, run_id) WHERE shown = 1"));
        // runs.id autoincrements.
        store
            .conn
            .execute("INSERT INTO runs(status) VALUES ('done')", [])
            .unwrap();
        assert_eq!(store.conn.last_insert_rowid(), 1);
    }
}
