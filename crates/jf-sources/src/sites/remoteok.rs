//! Remote OK (spec §3.1): JSON feed fetched once per scan, region EU.
//!
//! `https://remoteok.com/api` returns an array: a leading terms-of-service
//! object, then jobs (`id`, `position`, `company`, `location`, `tags`,
//! `description` HTML, `url`, `salary_min`/`salary_max` in USD per year).
//! The feed carries the full description, so no detail page is needed.
//! Its terms ask apps to link back to the job on Remote OK and name it as
//! the source; the job URL and the source list do both.

use crate::html::{fix_mojibake, html_to_text};
use crate::job::{Job, iso_date};
use crate::source::{BoxFuture, CollectCtx, Collected, Source, collect_once};
use jf_core::config::Region;
use jf_core::salary::from_api;
use serde_json::Value;

/// Source key.
pub const KEY: &str = "remoteok";

/// The feed URL.
pub const FEED_URL: &str = "https://remoteok.com/api";

/// A string field, double-encoded UTF-8 repaired (numbers are written
/// out; missing → empty).
fn field(item: &Value, name: &str) -> String {
    match item.get(name) {
        Some(Value::String(s)) => fix_mojibake(s),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// Parse the feed.
pub fn parse_feed(json: &str) -> Result<Vec<Job>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("invalid JSON: {e}"))?;
    let items = v.as_array().ok_or("expected a JSON array")?;
    let mut out = Vec::new();
    for item in items {
        let id = field(item, "id");
        let url = field(item, "url");
        let title = html_to_text(&field(item, "position"));
        if id.is_empty() || url.is_empty() {
            continue; // the terms-of-service object, or a broken entry
        }
        let tags: Vec<&str> = item
            .get("tags")
            .and_then(Value::as_array)
            .map(|t| t.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let location = html_to_text(&field(item, "location"));
        let mut details = Vec::new();
        if !location.is_empty() {
            details.push(location.clone());
        }
        if !tags.is_empty() {
            details.push(tags.join(", "));
        }
        let salary = from_api(
            item.get("salary_min").unwrap_or(&Value::Null),
            item.get("salary_max").unwrap_or(&Value::Null),
            Some("year"),
            Some("USD"),
        );
        out.push(
            Job::new(KEY, &id, &url, &title)
                .company(&html_to_text(&field(item, "company")))
                .details(&details.join(" · "))
                .geo(&location)
                .description(&html_to_text(&field(item, "description")))
                .salary(salary)
                .apply_url(&field(item, "apply_url"))
                .posted(iso_date(&field(item, "date"))),
        );
    }
    Ok(out)
}

/// The Remote OK source.
#[derive(Debug, Clone, Copy, Default)]
pub struct RemoteOk;

impl Source for RemoteOk {
    fn key(&self) -> &str {
        KEY
    }

    fn region(&self) -> Region {
        Region::Eu
    }

    fn collect<'a>(&'a self, ctx: &'a CollectCtx<'a>) -> BoxFuture<'a, Collected> {
        Box::pin(collect_once(KEY, ctx, FEED_URL, parse_feed))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use jf_core::salary::SalaryPeriod;

    /// The captured feed (plan 4.0).
    const FIXTURE: &str = include_str!("../../../../fixtures/remoteok/listing.json");

    #[test]
    fn parses_fixture() {
        let jobs = parse_feed(FIXTURE).unwrap();
        assert_eq!(jobs.len(), 10, "terms object skipped");
        let first = &jobs[0];
        assert_eq!(first.id, "remoteok:1138681");
        assert_eq!(first.title, "Senior Security Engineer AI and Cloud");
        assert_eq!(first.company, "SimSpace Corporation");
        assert!(first.url.starts_with("https://remoteok.com/remote-jobs/"));
        let apply = first.apply_url.as_deref().unwrap();
        assert!(apply.starts_with("https://remoteok.com/remote-jobs/"), "{apply}");
        let sal = first.salary.as_ref().unwrap();
        assert_eq!((sal.lo, sal.hi, sal.period), (110_000, 170_000, SalaryPeriod::Year));
        assert_eq!(sal.currency.as_deref(), Some("USD"));
        assert!(
            first
                .description
                .as_ref()
                .unwrap()
                .starts_with("The weaponization of AI")
        );
        insta::assert_json_snapshot!("remoteok_feed", jobs);
    }

    #[test]
    fn edge_cases() {
        let json = r#"[{"legal":"terms"},
            {"id":7,"position":"PM &amp; Lead","company":"A","url":"https://remoteok.com/remote-jobs/x-7",
             "salary_min":0,"salary_max":0,"location":"Europe","tags":["pm","exec"]},
            {"id":"8","position":"","url":""}]"#;
        let jobs = parse_feed(json).unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].id, "remoteok:7");
        assert_eq!(jobs[0].title, "PM & Lead");
        assert_eq!(jobs[0].salary, None, "zero salary means none");
        assert_eq!(jobs[0].geo, "Europe");
        assert_eq!(jobs[0].details, "Europe · pm, exec");
        assert_eq!(jobs[0].description, None);
        assert_eq!(jobs[0].apply_url, None, "no apply_url field");
        assert!(parse_feed("{}").is_err());
        assert!(parse_feed("not json").unwrap_err().starts_with("invalid JSON"));
    }
}
