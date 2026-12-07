//! Persisted per-host cooldowns (spec §4, plan task 3.5).
//!
//! `cooldown.json` maps a host key to the time it may be asked again:
//! `{ "linkedin.com": "2026-12-07T15:00:00Z" }`. It is loaded at scan start
//! (expired entries dropped), updated when a host goes into cooldown, and
//! saved atomically so the pause survives restarts. A cooled host is skipped
//! for the rest of the scan; a cooldown on a domain also covers its
//! subdomains.
//!
//! A missing file means no cooldowns. An unreadable or corrupt file is also
//! treated as empty (and replaced on the next save), so a damaged file never
//! blocks scanning.

use crate::limiter::{host_key, is_subdomain};
use chrono::{DateTime, SecondsFormat, Utc};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// Failure saving the cooldown file.
#[derive(Debug, thiserror::Error)]
pub enum CooldownError {
    /// Writing or renaming the file failed.
    #[error("cannot write {path}: {source}")]
    Write {
        /// The file being written.
        path: PathBuf,
        /// The I/O error.
        source: std::io::Error,
    },
}

/// Cooldowns by host key, shared by the source tasks of a scan.
#[derive(Debug)]
pub struct CooldownStore {
    /// Path of `cooldown.json`.
    path: PathBuf,
    /// Host key → paused until.
    hosts: Mutex<BTreeMap<String, DateTime<Utc>>>,
}

impl CooldownStore {
    /// Load the file at `path`, dropping entries that ended by `now`.
    pub fn load(path: impl Into<PathBuf>, now: DateTime<Utc>) -> Self {
        let path = path.into();
        let hosts = std::fs::read_to_string(&path).map(|t| parse(&t)).unwrap_or_default();
        let store = Self {
            path,
            hosts: Mutex::new(hosts),
        };
        store.prune(now);
        store
    }

    /// An empty store that saves to `path`.
    pub fn empty(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            hosts: Mutex::new(BTreeMap::new()),
        }
    }

    /// The file this store saves to.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Lock the map (a poisoned lock still holds valid data).
    fn map(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, DateTime<Utc>>> {
        self.hosts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Drop entries that ended by `now`.
    pub fn prune(&self, now: DateTime<Utc>) {
        self.map().retain(|_, until| *until > now);
    }

    /// When a host may be asked again, if it is cooling down at `now`: its
    /// own entry or that of a parent domain, whichever ends last.
    pub fn paused_until(&self, host: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let key = host_key(host);
        self.map()
            .iter()
            .filter(|(h, until)| **until > now && (**h == key || is_subdomain(&key, h)))
            .map(|(_, until)| *until)
            .max()
    }

    /// Pause a host until `until`; an existing later end is kept.
    pub fn set(&self, host: &str, until: DateTime<Utc>) {
        let mut map = self.map();
        let entry = map.entry(host_key(host)).or_insert(until);
        if until > *entry {
            *entry = until;
        }
    }

    /// All entries, sorted by host.
    pub fn entries(&self) -> Vec<(String, DateTime<Utc>)> {
        self.map().iter().map(|(h, u)| (h.clone(), *u)).collect()
    }

    /// Write the file atomically (temp file + rename), pretty JSON.
    pub fn save(&self) -> Result<(), CooldownError> {
        let text = render(&self.map());
        let tmp = self.path.with_extension("json.tmp");
        let err = |source| CooldownError::Write {
            path: self.path.clone(),
            source,
        };
        std::fs::write(&tmp, text).map_err(err)?;
        std::fs::rename(&tmp, &self.path).map_err(err)
    }
}

/// Parse the file text; bad entries are skipped, bad JSON gives nothing.
fn parse(text: &str) -> BTreeMap<String, DateTime<Utc>> {
    let raw: BTreeMap<String, String> = serde_json::from_str(text).unwrap_or_default();
    raw.into_iter()
        .filter_map(|(h, t)| {
            let until = DateTime::parse_from_rfc3339(&t).ok()?.with_timezone(&Utc);
            Some((host_key(&h), until))
        })
        .collect()
}

/// Render the map as pretty JSON with RFC 3339 UTC times.
fn render(map: &BTreeMap<String, DateTime<Utc>>) -> String {
    let raw: BTreeMap<&str, String> = map
        .iter()
        .map(|(h, u)| (h.as_str(), u.to_rfc3339_opts(SecondsFormat::Secs, true)))
        .collect();
    let mut text = serde_json::to_string_pretty(&raw).unwrap_or_else(|_| "{}".to_string());
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use chrono::{Duration, TimeZone};

    /// Fixed now.
    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 7, 9, 0, 0).unwrap()
    }

    #[test]
    fn missing_or_corrupt_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("cooldown.json");
        assert!(CooldownStore::load(&p, now()).entries().is_empty());
        std::fs::write(&p, "{not json").unwrap();
        assert!(CooldownStore::load(&p, now()).entries().is_empty());
    }

    #[test]
    fn save_load_round_trip_prunes_expired() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("cooldown.json");
        let s = CooldownStore::empty(&p);
        s.set("www.LinkedIn.com", now() + Duration::hours(6));
        s.set("remoteok.com", now() + Duration::minutes(5));
        s.save().unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("\"linkedin.com\": \"2026-12-07T15:00:00Z\""), "{text}");
        assert!(!dir.path().join("cooldown.json.tmp").exists());

        let later = now() + Duration::hours(1);
        let s2 = CooldownStore::load(&p, later);
        assert_eq!(
            s2.entries(),
            vec![("linkedin.com".to_string(), now() + Duration::hours(6))]
        );
    }

    #[test]
    fn bad_entries_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("cooldown.json");
        std::fs::write(&p, r#"{"a.com": "garbage", "b.com": "2026-12-08T00:00:00+02:00"}"#).unwrap();
        let s = CooldownStore::load(&p, now());
        assert_eq!(
            s.entries(),
            vec![(
                "b.com".to_string(),
                Utc.with_ymd_and_hms(2026, 12, 7, 22, 0, 0).unwrap()
            )]
        );
    }

    #[test]
    fn paused_until_covers_subdomains_and_expiry() {
        let s = CooldownStore::empty("unused.json");
        let until = now() + Duration::hours(6);
        s.set("linkedin.com", until);
        assert_eq!(s.paused_until("www.linkedin.com", now()), Some(until));
        assert_eq!(s.paused_until("lt.linkedin.com", now()), Some(until));
        assert_eq!(s.paused_until("notlinkedin.com", now()), None);
        assert_eq!(s.paused_until("linkedin.com", until), None, "ended");
    }

    #[test]
    fn set_keeps_later_end() {
        let s = CooldownStore::empty("unused.json");
        s.set("a.com", now() + Duration::hours(8));
        s.set("a.com", now() + Duration::hours(6));
        assert_eq!(s.paused_until("a.com", now()), Some(now() + Duration::hours(8)));
        s.set("a.com", now() + Duration::hours(9));
        assert_eq!(s.paused_until("a.com", now()), Some(now() + Duration::hours(9)));
    }

    #[test]
    fn save_error_reported() {
        let s = CooldownStore::empty("/nonexistent-dir-jf/cooldown.json");
        s.set("a.com", now() + Duration::hours(1));
        assert!(matches!(s.save(), Err(CooldownError::Write { .. })));
    }
}
