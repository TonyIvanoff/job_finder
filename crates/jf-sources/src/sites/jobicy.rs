//! Jobicy (spec §3.1): JSON API, one request per keyword, region EU.
//!
//! `https://jobicy.com/api/v2/remote-jobs?count=50&geo=europe&tag={kw}`
//! returns `jobs[]`: `id`, `url`, `jobTitle`, `companyName`, `jobGeo`,
//! `jobLevel`, `jobType[]`, `jobDescription` (HTML, full), `salaryMin`/
//! `salaryMax`/`salaryCurrency`/`salaryPeriod`. The description comes with
//! the API, so no detail page is needed. Its notice asks apps to credit
//! Jobicy and link to the original job URL; the job URL and the source list
//! do both.

use crate::html::html_to_text;
use crate::job::{Job, iso_date};
use crate::source::{BoxFuture, CollectCtx, Collected, Source, collect_per_keyword};
use jf_core::config::Region;
use jf_core::salary::from_api;
use serde_json::Value;

/// Source key.
pub const KEY: &str = "jobicy";

/// The API URL for a keyword.
pub fn api_url(kw: &str) -> String {
    let kw: String = url::form_urlencoded::byte_serialize(kw.as_bytes()).collect();
    format!("https://jobicy.com/api/v2/remote-jobs?count=50&geo=europe&tag={kw}")
}

/// A string field (numbers written out; missing → empty).
fn field(v: &Value, name: &str) -> String {
    match v.get(name) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// A string-array field joined by ", ".
fn list(v: &Value, name: &str) -> String {
    v.get(name)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
        .unwrap_or_default()
}

/// Parse an API response.
pub fn parse_api(json: &str) -> Result<Vec<Job>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("invalid JSON: {e}"))?;
    let Some(items) = v.get("jobs").and_then(Value::as_array) else {
        // No match for the tag: the API answers without a jobs list.
        return if v.is_object() {
            Ok(Vec::new())
        } else {
            Err("expected a JSON object".into())
        };
    };
    let mut out = Vec::new();
    for item in items {
        let (id, url) = (field(item, "id"), field(item, "url"));
        if id.is_empty() || url.is_empty() {
            continue;
        }
        let geo = html_to_text(&field(item, "jobGeo"));
        let details: Vec<String> = [geo.clone(), field(item, "jobLevel"), list(item, "jobType")]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect();
        let currency = field(item, "salaryCurrency");
        let period = field(item, "salaryPeriod");
        let salary = from_api(
            item.get("salaryMin").unwrap_or(&Value::Null),
            item.get("salaryMax").unwrap_or(&Value::Null),
            (!period.is_empty()).then_some(period.as_str()),
            (!currency.is_empty()).then_some(currency.as_str()),
        );
        out.push(
            Job::new(KEY, &id, &url, &html_to_text(&field(item, "jobTitle")))
                .company(&html_to_text(&field(item, "companyName")))
                .details(&details.join(" · "))
                .geo(&geo)
                .description(&html_to_text(&field(item, "jobDescription")))
                .salary(salary)
                .posted(iso_date(&field(item, "pubDate"))),
        );
    }
    Ok(out)
}

/// The Jobicy source.
#[derive(Debug, Clone, Copy, Default)]
pub struct Jobicy;

impl Source for Jobicy {
    fn key(&self) -> &str {
        KEY
    }

    fn region(&self) -> Region {
        Region::Eu
    }

    fn collect<'a>(&'a self, ctx: &'a CollectCtx<'a>) -> BoxFuture<'a, Collected> {
        Box::pin(collect_per_keyword(KEY, ctx, api_url, parse_api))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use jf_core::salary::SalaryPeriod;

    /// The captured response (plan 4.0).
    const FIXTURE: &str = include_str!("../../../../fixtures/jobicy/listing.json");

    #[test]
    fn urls() {
        assert_eq!(
            api_url("project manager"),
            "https://jobicy.com/api/v2/remote-jobs?count=50&geo=europe&tag=project+manager"
        );
    }

    #[test]
    fn parses_fixture() {
        let jobs = parse_api(FIXTURE).unwrap();
        assert_eq!(jobs.len(), 10);
        let first = &jobs[0];
        assert_eq!(first.id, "jobicy:167949");
        assert_eq!(first.title, "Trust Global Partnership Manager, UK");
        assert_eq!(first.company, "Concentric");
        assert_eq!(first.geo, "UK");
        assert_eq!(first.details, "UK · Director · Full-Time");
        let sal = first.salary.as_ref().unwrap();
        assert_eq!((sal.lo, sal.hi, sal.period), (60_000, 60_000, SalaryPeriod::Year));
        assert_eq!(sal.currency.as_deref(), Some("GBP"));
        assert!(first.description.as_ref().unwrap().starts_with("Are you interested"));
        insta::assert_json_snapshot!("jobicy_api", jobs);
    }

    #[test]
    fn edge_cases() {
        assert!(parse_api(r#"{"success":true,"jobCount":0}"#).unwrap().is_empty());
        assert!(parse_api("[]").is_err());
        assert!(parse_api("nope").is_err());
        let jobs =
            parse_api(r#"{"jobs":[{"id":1,"url":"https://jobicy.com/jobs/1-pm","jobTitle":"PM"},{"id":2}]}"#).unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].salary, None);
    }
}
