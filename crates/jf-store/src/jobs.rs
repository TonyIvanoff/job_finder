//! The `jobs` table (spec §2.3, plan task 2.3): one row per job ever seen.

use crate::{Store, StoreError};
use rusqlite::{Connection, params};

/// Longest stored title, in characters.
pub const MAX_TITLE: usize = 200;
/// Longest stored company name, in characters.
pub const MAX_COMPANY: usize = 120;
/// Longest stored listing details, in characters.
pub const MAX_DETAILS: usize = 400;
/// Longest stored description, in characters (spec §2.3, §3.4).
pub const MAX_DESCRIPTION: usize = 12_000;

/// A collected job to store.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct JobRow<'a> {
    /// Stable id `<site>:<num>`.
    pub id: &'a str,
    /// Source key (`cvbankas`, `linkedin`, a custom portal id, …).
    pub site: &'a str,
    /// Canonical job URL.
    pub url: &'a str,
    /// Title (cut to [`MAX_TITLE`]).
    pub title: &'a str,
    /// Company (cut to [`MAX_COMPANY`]).
    pub company: &'a str,
    /// Listing details (cut to [`MAX_DETAILS`]).
    pub details: &'a str,
    /// Full description, if fetched (cut to [`MAX_DESCRIPTION`]; empty = none).
    pub description: Option<&'a str>,
    /// Raw salary from the source, as JSON, if any.
    pub salary_json: Option<&'a str>,
    /// Apply link, if the source named one (a newer one replaces the stored).
    pub apply_url: Option<&'a str>,
}

/// The first `max` characters of `s`.
fn cut(s: &str, max: usize) -> &str {
    s.char_indices().nth(max).map_or(s, |(i, _)| &s[..i])
}

impl Store {
    /// Insert or refresh jobs in one transaction (spec §2.3,
    /// `INSERT … ON CONFLICT`). New rows get `first_seen = last_seen = now`.
    /// Existing rows get `last_seen = now`; their stored `description`,
    /// `salary_json` and `fetched_at` are kept when already set, otherwise
    /// filled from this collection. Listing fields (title, company, …) keep
    /// their first-seen values. `fetched_at = now` marks a
    /// job collected with a description. A new apply link replaces the
    /// stored one; none keeps it.
    pub fn upsert_jobs(&mut self, jobs: &[JobRow<'_>], now: &str) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        upsert_jobs_on(&tx, jobs, now)?;
        tx.commit()?;
        Ok(())
    }
}

/// [`Store::upsert_jobs`] on an open connection or transaction; the caller
/// owns the transaction.
pub(crate) fn upsert_jobs_on(conn: &Connection, jobs: &[JobRow<'_>], now: &str) -> Result<(), StoreError> {
    {
        let mut stmt = conn.prepare(
            "INSERT INTO jobs(id, site, url, title, company, details, first_seen, last_seen,
                                  description, salary_json, fetched_at, apply_url)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(id) DO UPDATE SET
                     last_seen = excluded.last_seen,
                     apply_url = COALESCE(excluded.apply_url, jobs.apply_url),
                     description = COALESCE(jobs.description, excluded.description),
                     salary_json = COALESCE(jobs.salary_json, excluded.salary_json),
                     fetched_at = COALESCE(jobs.fetched_at, excluded.fetched_at)",
        )?;
        for j in jobs {
            let description = j.description.filter(|d| !d.is_empty()).map(|d| cut(d, MAX_DESCRIPTION));
            let fetched_at = description.map(|_| now);
            stmt.execute(params![
                j.id,
                j.site,
                j.url,
                cut(j.title, MAX_TITLE),
                cut(j.company, MAX_COMPANY),
                cut(j.details, MAX_DETAILS),
                now,
                description,
                j.salary_json,
                fetched_at,
                j.apply_url.filter(|u| !u.is_empty()),
            ])?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// A stored jobs row, as read back.
    #[derive(Debug, PartialEq)]
    struct Stored {
        title: String,
        company: String,
        details: String,
        first_seen: String,
        last_seen: String,
        description: Option<String>,
        salary_json: Option<String>,
        fetched_at: Option<String>,
    }

    /// Read one job row.
    fn get(store: &Store, id: &str) -> Stored {
        store
            .conn
            .query_row(
                "SELECT title, company, details, first_seen, last_seen, description, salary_json,
                        fetched_at FROM jobs WHERE id = ?1",
                [id],
                |r| {
                    Ok(Stored {
                        title: r.get(0)?,
                        company: r.get(1)?,
                        details: r.get(2)?,
                        first_seen: r.get(3)?,
                        last_seen: r.get(4)?,
                        description: r.get(5)?,
                        salary_json: r.get(6)?,
                        fetched_at: r.get(7)?,
                    })
                },
            )
            .unwrap()
    }

    /// A temp store.
    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("jobs.db")).unwrap();
        (dir, store)
    }

    /// A listing-only job.
    fn listing(id: &str) -> JobRow<'_> {
        JobRow {
            id,
            site: "cvbankas",
            url: "https://www.cvbankas.lt/pm/1-2",
            title: "IT Project Manager",
            company: "UAB X",
            details: "Vilnius",
            ..Default::default()
        }
    }

    /// Insert, then refresh: last_seen moves, first_seen stays; a cached
    /// description/salary/fetched_at is kept, a missing one is filled.
    #[test]
    fn upsert_keeps_cached_fields() {
        let (_dir, mut store) = store();
        let first = JobRow {
            description: Some("Full text"),
            salary_json: Some("[3000,4000,false,\"month\",null]"),
            ..listing("cvbankas:1")
        };
        store
            .upsert_jobs(&[first, listing("cvbankas:2")], "2026-12-01T10:00:00")
            .unwrap();
        let a = get(&store, "cvbankas:1");
        assert_eq!(a.first_seen, "2026-12-01T10:00:00");
        assert_eq!(a.last_seen, "2026-12-01T10:00:00");
        assert_eq!(a.fetched_at.as_deref(), Some("2026-12-01T10:00:00"));
        assert_eq!(get(&store, "cvbankas:2").description, None);

        // Second scan: a different description for 1 (ignored), one for 2
        // (filled), and a changed title (first value kept).
        let again = JobRow {
            title: "Renamed",
            description: Some("Newer text"),
            salary_json: Some("[1,2,false,\"month\",null]"),
            ..listing("cvbankas:1")
        };
        let two = JobRow {
            description: Some("Text for 2"),
            ..listing("cvbankas:2")
        };
        store.upsert_jobs(&[again, two], "2026-12-02T10:00:00").unwrap();
        let a = get(&store, "cvbankas:1");
        assert_eq!(
            a,
            Stored {
                title: "IT Project Manager".into(),
                company: "UAB X".into(),
                details: "Vilnius".into(),
                first_seen: "2026-12-01T10:00:00".into(),
                last_seen: "2026-12-02T10:00:00".into(),
                description: Some("Full text".into()),
                salary_json: Some("[3000,4000,false,\"month\",null]".into()),
                fetched_at: Some("2026-12-01T10:00:00".into()),
            }
        );
        let b = get(&store, "cvbankas:2");
        assert_eq!(b.description.as_deref(), Some("Text for 2"));
        assert_eq!(b.fetched_at.as_deref(), Some("2026-12-02T10:00:00"));
        assert_eq!(b.first_seen, "2026-12-01T10:00:00");
    }

    /// The apply link: stored, replaced by a newer one, kept when a later
    /// collection has none.
    #[test]
    fn upsert_apply_url() {
        let (_dir, mut store) = store();
        let read = |s: &Store| -> Option<String> {
            s.conn
                .query_row("SELECT apply_url FROM jobs WHERE id = 'x:1'", [], |r| r.get(0))
                .unwrap()
        };
        store.upsert_jobs(&[listing("x:1")], "t1").unwrap();
        assert_eq!(read(&store), None);
        let with = JobRow {
            apply_url: Some("https://a.lt/apply"),
            ..listing("x:1")
        };
        store.upsert_jobs(&[with], "t2").unwrap();
        assert_eq!(read(&store).as_deref(), Some("https://a.lt/apply"));
        store.upsert_jobs(&[listing("x:1")], "t3").unwrap();
        assert_eq!(read(&store).as_deref(), Some("https://a.lt/apply"));
        let newer = JobRow {
            apply_url: Some("https://a.lt/apply2"),
            ..listing("x:1")
        };
        store.upsert_jobs(&[newer], "t4").unwrap();
        assert_eq!(read(&store).as_deref(), Some("https://a.lt/apply2"));
    }

    /// Fields are cut to their limits by characters; an empty description
    /// counts as none.
    #[test]
    fn upsert_truncates_by_chars() {
        let (_dir, mut store) = store();
        let title = "ą".repeat(250);
        let company = "c".repeat(130);
        let details = "d".repeat(500);
        let description = "ž".repeat(13_000);
        let job = JobRow {
            title: &title,
            company: &company,
            details: &details,
            description: Some(&description),
            ..listing("x:1")
        };
        store
            .upsert_jobs(
                &[
                    job,
                    JobRow {
                        description: Some(""),
                        ..listing("x:2")
                    },
                ],
                "t",
            )
            .unwrap();
        let s = get(&store, "x:1");
        assert_eq!(s.title.chars().count(), MAX_TITLE);
        assert_eq!(s.company.chars().count(), MAX_COMPANY);
        assert_eq!(s.details.chars().count(), MAX_DETAILS);
        assert_eq!(s.description.unwrap().chars().count(), MAX_DESCRIPTION);
        let e = get(&store, "x:2");
        assert_eq!((e.description, e.fetched_at), (None, None));
        assert_eq!(cut("abc", 5), "abc");
        assert_eq!(cut("abc", 0), "");
    }
}
