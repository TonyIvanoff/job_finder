//! The collected job and its helpers (spec §3.3, plan task 4.1): ids, URL
//! canonicalisation, length limits, the slug title fallback and
//! de-duplication.

use chrono::NaiveDate;
use jf_core::salary::RawSalary;
use jf_core::text::slug_words;
use md5::{Digest, Md5};
use regex::Regex;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// Longest title, in characters (spec §3.3).
pub const MAX_TITLE: usize = 200;
/// Longest company name, in characters.
pub const MAX_COMPANY: usize = 120;
/// Longest listing details, in characters.
pub const MAX_DETAILS: usize = 400;
/// Longest description, in characters.
pub const MAX_DESCRIPTION: usize = 12_000;
/// Longest location text, in characters.
pub const MAX_GEO: usize = 200;
/// Longest apply link, in characters (longer ones are dropped).
pub const MAX_APPLY_URL: usize = 2_000;

/// One job as a source found it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct Job {
    /// Stable id: `<site>:<num>`, or `<site>:<first 12 hex of MD5>`.
    pub id: String,
    /// Source key.
    pub site: String,
    /// Canonical job URL.
    pub url: String,
    /// Title (never empty: falls back to the URL slug words).
    pub title: String,
    /// Employer; may be empty.
    pub company: String,
    /// Short listing text (place, salary line, …).
    pub details: String,
    /// Location as the source states it (for EU eligibility); may be empty.
    pub geo: String,
    /// Full description when the listing carries it (APIs, RSS).
    pub description: Option<String>,
    /// Salary when the listing states one.
    pub salary: Option<RawSalary>,
    /// Where to apply / send a CV, when the source names a link (http/https).
    pub apply_url: Option<String>,
    /// When the ad was posted, if the source gives a date (APIs, feeds,
    /// LinkedIn, cvonline). Boards that only say "prieš 3 d." leave it empty;
    /// see [`age_days`].
    pub posted: Option<NaiveDate>,
}

impl Job {
    /// A job with limits applied: fields trimmed, whitespace collapsed and cut
    /// to their maximum lengths, URL canonicalised, an empty title replaced
    /// by the URL's slug words. `key` is the source's own id (a number) or,
    /// if empty, the URL is hashed.
    pub fn new(site: &str, key: &str, url: &str, title: &str) -> Self {
        let url = canonical_url(url);
        let mut title = clean(title, MAX_TITLE);
        if title.is_empty() {
            title = clean(&slug_words(&url), MAX_TITLE);
        }
        let key = if key.trim().is_empty() { url.as_str() } else { key };
        Self {
            id: job_id(site, key),
            site: site.to_string(),
            url,
            title,
            ..Self::default()
        }
    }

    /// Set the company (cleaned, cut).
    pub fn company(mut self, s: &str) -> Self {
        self.company = clean(s, MAX_COMPANY);
        self
    }

    /// Set the details (cleaned, cut).
    pub fn details(mut self, s: &str) -> Self {
        self.details = clean(s, MAX_DETAILS);
        self
    }

    /// Set the location text (cleaned, cut).
    pub fn geo(mut self, s: &str) -> Self {
        self.geo = clean(s, MAX_GEO);
        self
    }

    /// Set the description (trimmed, cut; blank → none). Line breaks are kept.
    pub fn description(mut self, s: &str) -> Self {
        let d = cut(s.trim(), MAX_DESCRIPTION);
        self.description = (!d.is_empty()).then(|| d.to_string());
        self
    }

    /// Set the salary.
    pub fn salary(mut self, s: Option<RawSalary>) -> Self {
        self.salary = s;
        self
    }

    /// Set the apply link from an absolute URL (kept only if http/https and
    /// not too long; see [`apply_link`]).
    pub fn apply_url(mut self, s: &str) -> Self {
        self.apply_url = apply_link(None, s);
        self
    }

    /// Set the posting date.
    pub fn posted(mut self, d: Option<NaiveDate>) -> Self {
        self.posted = d;
        self
    }

    /// The salary as stored in `jobs.salary_json`.
    pub fn salary_json(&self) -> Option<String> {
        self.salary.as_ref().and_then(|s| serde_json::to_string(s).ok())
    }

    /// Amount of text, to keep the richest variant of a duplicate.
    fn text_len(&self) -> usize {
        self.title.len() + self.company.len() + self.details.len() + self.description.as_ref().map_or(0, String::len)
    }
}

/// The first `max` characters of `s`.
pub fn cut(s: &str, max: usize) -> &str {
    s.char_indices().nth(max).map_or(s, |(i, _)| &s[..i])
}

/// Whitespace collapsed to single spaces, trimmed, cut to `max` characters.
pub fn clean(s: &str, max: usize) -> String {
    let joined = s.split_whitespace().collect::<Vec<_>>().join(" ");
    cut(&joined, max).to_string()
}

/// A job id: `<site>:<key>` for a numeric key (digits, optionally joined by
/// `-`, as cvbankas uses), else `<site>:` + the first 12 hex chars of the
/// MD5 of the key (spec §3.3).
pub fn job_id(site: &str, key: &str) -> String {
    let key = key.trim();
    let numeric = !key.is_empty()
        && key.chars().all(|c| c.is_ascii_digit() || c == '-')
        && key.chars().next().is_some_and(|c| c.is_ascii_digit())
        && key.chars().last().is_some_and(|c| c.is_ascii_digit());
    if numeric {
        format!("{site}:{key}")
    } else {
        format!("{site}:{}", md5_12(key))
    }
}

/// The first 12 lowercase hex characters of the MD5 of `s`.
pub fn md5_12(s: &str) -> String {
    let digest = Md5::digest(s.as_bytes());
    digest.iter().take(6).map(|b| format!("{b:02x}")).collect()
}

/// The canonical form of a job URL: lowercase scheme and host, no fragment,
/// no query (spec §3.3). Unparseable input is returned trimmed.
pub fn canonical_url(url: &str) -> String {
    match url::Url::parse(url.trim()) {
        Ok(mut u) => {
            u.set_fragment(None);
            u.set_query(None);
            u.to_string()
        }
        Err(_) => url.trim().to_string(),
    }
}

/// The date part (`YYYY-MM-DD`) at the start of an ISO / RFC 3339 timestamp.
pub fn iso_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.trim().get(..10)?, "%Y-%m-%d").ok()
}

/// "prieš 3 d." / "prieš 17 val." / "prieš 1 sav." / "prieš apie 2 mėnesius"
/// (Lithuanian listing ages); group 1 = number, group 2 = unit.
static AGO: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i)\bprieš\s+(?:apie\s+)?(\d{1,3})\s*(min|val|d|dien|sav|mėn)").ok());

/// A date `YYYY-MM-DD` standing alone in a text (LinkedIn / cvonline details).
static ISO_DAY: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?:^|[\s·(])(\d{4}-\d{2}-\d{2})(?:$|[\s·)])").ok());

/// The age in days a listing text states: a "prieš N …" phrase (minutes and
/// hours = 0 days, weeks = 7, months = 30), else a lone ISO date compared
/// with `today`. `None` if the text names no age.
pub fn age_in_text(text: &str, today: NaiveDate) -> Option<i64> {
    if let Some(c) = AGO.as_ref().and_then(|re| re.captures(text)) {
        let n: i64 = c.get(1)?.as_str().parse().ok()?;
        let unit = c.get(2)?.as_str().to_lowercase();
        let days = match unit.as_str() {
            "min" | "val" => 0,
            "sav" => n * 7,
            "mėn" => n * 30,
            _ => n,
        };
        return Some(days);
    }
    let day = ISO_DAY.as_ref()?.captures(text)?.get(1)?.as_str();
    iso_date(day).map(|d| (today - d).num_days())
}

/// A job's age in days on `today`: its posting date, else the age its
/// listing details state. `None` when unknown (such jobs are kept).
pub fn age_days(job: &Job, today: NaiveDate) -> Option<i64> {
    job.posted
        .map(|d| (today - d).num_days())
        .or_else(|| age_in_text(&job.details, today))
}

/// An apply link: `href` resolved against `base` (when given), kept only if
/// it is an http(s) URL of at most [`MAX_APPLY_URL`] characters. The query
/// is kept (application forms use it); the fragment is dropped.
pub fn apply_link(base: Option<&str>, href: &str) -> Option<String> {
    let href = href.trim();
    if href.is_empty() {
        return None;
    }
    let parsed = match base.and_then(|b| url::Url::parse(b).ok()) {
        Some(b) => b.join(href).ok()?,
        None => url::Url::parse(href).ok()?,
    };
    let mut u = parsed;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        return None;
    }
    u.set_fragment(None);
    let s = u.to_string();
    (s.chars().count() <= MAX_APPLY_URL).then_some(s)
}

/// Jobs by id, keeping the variant with the most text (spec §3.3), in
/// first-seen order.
#[derive(Debug, Default)]
pub struct JobSet {
    /// Jobs in first-seen order.
    jobs: Vec<Job>,
    /// Id → index in `jobs`.
    index: BTreeMap<String, usize>,
}

impl JobSet {
    /// An empty set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a job; returns `true` if its id is new.
    pub fn add(&mut self, job: Job) -> bool {
        match self.index.get(&job.id) {
            Some(&i) => {
                if job.text_len() > self.jobs[i].text_len() {
                    self.jobs[i] = job;
                }
                false
            }
            None => {
                self.index.insert(job.id.clone(), self.jobs.len());
                self.jobs.push(job);
                true
            }
        }
    }

    /// Whether an id is in the set.
    pub fn contains(&self, id: &str) -> bool {
        self.index.contains_key(id)
    }

    /// Number of jobs.
    pub fn len(&self) -> usize {
        self.jobs.len()
    }

    /// Whether the set is empty.
    pub fn is_empty(&self) -> bool {
        self.jobs.is_empty()
    }

    /// The jobs in first-seen order.
    pub fn into_vec(self) -> Vec<Job> {
        self.jobs
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use jf_core::salary::SalaryPeriod;

    #[test]
    fn ids() {
        assert_eq!(job_id("remoteok", "1138681"), "remoteok:1138681");
        assert_eq!(job_id("cvbankas", "1-14198416"), "cvbankas:1-14198416");
        assert_eq!(job_id("x", "https://a.lt/j"), format!("x:{}", md5_12("https://a.lt/j")));
        assert_eq!(md5_12(""), "d41d8cd98f00");
        assert_eq!(md5_12("abc"), "900150983cd2");
        assert!(job_id("x", "-12").starts_with("x:") && job_id("x", "-12").len() == 14);
    }

    #[test]
    fn urls() {
        assert_eq!(
            canonical_url(" https://remoteOK.com/remote-jobs/x-1?ref=a#top "),
            "https://remoteok.com/remote-jobs/x-1"
        );
        assert_eq!(canonical_url("not a url "), "not a url");
    }

    #[test]
    fn ages() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        let at = |s: &str| age_in_text(s, today);
        assert_eq!(at("NAUJAS · prieš 17 val. · Vilnius"), Some(0));
        assert_eq!(at("prieš 3 d. · Vilnius"), Some(3));
        assert_eq!(at("Prieš 45 min"), Some(0));
        assert_eq!(at("prieš 1 sav. · Kaunas"), Some(7));
        assert_eq!(at("Paskelbta prieš apie 2 mėnesius"), Some(60));
        assert_eq!(at("prieš 11 dienų"), Some(11));
        assert_eq!(at("5000 €/mėn. prieš mokesčius"), None, "tax phrase is not an age");
        assert_eq!(at("Vilnius · Hybrid · 2026-11-01"), Some(40));
        assert_eq!(at("Kaunas, Lithuania (Hybrid) · 2026-12-04"), Some(7));
        assert_eq!(at("ref 12026-11-011"), None);
        assert_eq!(at(""), None);
        assert_eq!(
            iso_date("2026-12-06T16:00:27+00:00"),
            NaiveDate::from_ymd_opt(2026, 12, 6)
        );
        assert_eq!(iso_date("12/06"), None);

        let j = Job::new("x", "1", "https://x.lt/1", "PM").details("prieš 40 d.");
        assert_eq!(age_days(&j, today), Some(40));
        let dated = j.posted(NaiveDate::from_ymd_opt(2026, 12, 1));
        assert_eq!(age_days(&dated, today), Some(10), "the date wins over the text");
        assert_eq!(age_days(&Job::new("x", "2", "https://x.lt/2", "PM"), today), None);
    }

    #[test]
    fn apply_links() {
        let base = Some("https://www.cv.lt/x-428808960");
        assert_eq!(
            apply_link(base, "/jobs/428808960/apply-2-ats?redirect=aHR0#top").as_deref(),
            Some("https://www.cv.lt/jobs/428808960/apply-2-ats?redirect=aHR0")
        );
        assert_eq!(
            apply_link(None, " https://remoteOK.com/l/1 ").as_deref(),
            Some("https://remoteok.com/l/1")
        );
        assert_eq!(apply_link(base, "javascript:void(0)"), None);
        assert_eq!(apply_link(base, "mailto:hr@x.lt"), None);
        assert_eq!(apply_link(None, "/relative"), None);
        assert_eq!(apply_link(base, "  "), None);
        let long = format!("https://x.lt/{}", "a".repeat(MAX_APPLY_URL));
        assert_eq!(apply_link(None, &long), None);
        let j = Job::new("remoteok", "1", "https://remoteok.com/j/1", "PM").apply_url("ftp://x");
        assert_eq!(j.apply_url, None);
        let j = j.apply_url("https://remoteok.com/l/1");
        assert_eq!(j.apply_url.as_deref(), Some("https://remoteok.com/l/1"));
    }

    #[test]
    fn builder_cleans_and_cuts() {
        let long = "ą".repeat(300);
        let j = Job::new("cvbankas", "", "https://www.cvbankas.lt/projektu-vadovas/1-2?x=1", "  ")
            .company(&format!("  Acme \n UAB {long}"))
            .details("Kaune\n\n  prieš 2 val.")
            .description("  \n ")
            .salary(Some(RawSalary {
                lo: 1,
                hi: 2,
                net: true,
                period: SalaryPeriod::Month,
                currency: None,
            }));
        assert_eq!(j.url, "https://www.cvbankas.lt/projektu-vadovas/1-2");
        assert_eq!(j.title, "projektu vadovas");
        assert_eq!(j.id, job_id("cvbankas", "https://www.cvbankas.lt/projektu-vadovas/1-2"));
        assert_eq!(j.company.chars().count(), MAX_COMPANY);
        assert!(j.company.starts_with("Acme UAB ą"));
        assert_eq!(j.details, "Kaune prieš 2 val.");
        assert_eq!(j.description, None);
        assert_eq!(
            j.salary_json().as_deref(),
            Some(r#"{"lo":1,"hi":2,"net":true,"period":"month","currency":null}"#)
        );
    }

    #[test]
    fn set_keeps_richest_variant() {
        let mut s = JobSet::new();
        assert!(s.add(Job::new("a", "1", "https://a.lt/1", "T")));
        assert!(!s.add(Job::new("a", "1", "https://a.lt/1", "T").details("more text")));
        assert!(!s.add(Job::new("a", "1", "https://a.lt/1", "T")));
        assert!(s.add(Job::new("a", "2", "https://a.lt/2", "U")));
        assert!(s.contains("a:1") && s.len() == 2);
        let v = s.into_vec();
        assert_eq!(v[0].details, "more text");
        assert_eq!(v[1].id, "a:2");
    }
}
