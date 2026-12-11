//! Himalayas (spec §3.1, D33): JSON API, one request per keyword, region EU.
//!
//! `https://himalayas.app/jobs/api/search?q={kw}` returns `jobs[]`: `guid`
//! (the job page), `title`, `companyName`, `locationRestrictions[]`,
//! `timezoneRestrictions[]` (UTC offsets), `seniority[]`, `employmentType`,
//! `description` (HTML, full), `minSalary`/`maxSalary`/`currency`/
//! `salaryPeriod`. Job pages are bot-protected and never fetched: the API's
//! description is used. Location: the countries, else the time zones as
//! `UTC+n` (D35), else "Worldwide".

use crate::html::html_to_text;
use crate::job::Job;
use crate::source::{BoxFuture, CollectCtx, Collected, Source, collect_per_keyword};
use jf_core::config::Region;
use jf_core::salary::from_api;
use serde_json::Value;

/// Source key.
pub const KEY: &str = "himalayas";

/// The API URL for a keyword.
pub fn api_url(kw: &str) -> String {
    let kw: String = url::form_urlencoded::byte_serialize(kw.as_bytes()).collect();
    format!("https://himalayas.app/jobs/api/search?q={kw}")
}

/// A string field (missing → empty).
fn field(v: &Value, name: &str) -> String {
    v.get(name).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

/// A string-array field.
fn strings<'v>(v: &'v Value, name: &str) -> Vec<&'v str> {
    v.get(name)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

/// A UTC offset as `UTC+3`, `UTC-5`, `UTC+5.5`.
fn utc(offset: f64) -> String {
    let sign = if offset < 0.0 { '-' } else { '+' };
    format!("UTC{sign}{}", offset.abs())
}

/// The job's location text (D35).
pub fn location(item: &Value) -> String {
    let countries = strings(item, "locationRestrictions");
    if !countries.is_empty() {
        return countries.join(", ");
    }
    let zones: Vec<String> = item
        .get("timezoneRestrictions")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_f64).map(utc).collect())
        .unwrap_or_default();
    if zones.is_empty() {
        "Worldwide".to_string()
    } else {
        zones.join(", ")
    }
}

/// Parse an API response.
pub fn parse_api(json: &str) -> Result<Vec<Job>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("invalid JSON: {e}"))?;
    let Some(items) = v.get("jobs").and_then(Value::as_array) else {
        return if v.is_object() {
            Ok(Vec::new())
        } else {
            Err("expected a JSON object".into())
        };
    };
    let mut out = Vec::new();
    for item in items {
        let url = Some(field(item, "guid"))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| field(item, "applicationLink"));
        if url.is_empty() {
            continue;
        }
        let geo = location(item);
        let details: Vec<String> = [
            geo.clone(),
            strings(item, "seniority").join(", "),
            field(item, "employmentType"),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
        let currency = field(item, "currency");
        let period = field(item, "salaryPeriod");
        let salary = from_api(
            item.get("minSalary").unwrap_or(&Value::Null),
            item.get("maxSalary").unwrap_or(&Value::Null),
            (!period.is_empty()).then_some(period.as_str()),
            (!currency.is_empty()).then_some(currency.as_str()),
        );
        out.push(
            Job::new(KEY, "", &url, &html_to_text(&field(item, "title")))
                .company(&html_to_text(&field(item, "companyName")))
                .details(&details.join(" · "))
                .geo(&geo)
                .description(&html_to_text(&field(item, "description")))
                .salary(salary)
                .apply_url(&field(item, "applicationLink"))
                .posted(
                    item.get("pubDate")
                        .and_then(Value::as_i64)
                        .and_then(|s| chrono::DateTime::from_timestamp(s, 0))
                        .map(|t| t.date_naive()),
                ),
        );
    }
    Ok(out)
}

/// The Himalayas source.
#[derive(Debug, Clone, Copy, Default)]
pub struct Himalayas;

impl Source for Himalayas {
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
    use crate::job::job_id;
    use jf_core::location::eu_eligibility;
    use jf_core::salary::SalaryPeriod;
    use serde_json::json;

    /// The captured response (plan 4.0).
    const FIXTURE: &str = include_str!("../../../../fixtures/himalayas/listing.json");

    #[test]
    fn parses_fixture() {
        let jobs = parse_api(FIXTURE).unwrap();
        assert_eq!(jobs.len(), 10);
        let first = &jobs[0];
        let url =
            "https://himalayas.app/companies/green-ocean-property-management/jobs/hoa-property-manager-9146403384";
        assert_eq!(first.url, url);
        assert_eq!(first.id, job_id(KEY, url));
        assert_eq!(first.title, "HOA Property Manager");
        assert_eq!(first.geo, "Philippines");
        assert_eq!(first.details, "Philippines · Manager · Full Time");
        let sal = first.salary.as_ref().unwrap();
        assert_eq!((sal.lo, sal.period), (10, SalaryPeriod::Hour));
        assert!(first.description.is_some());
        assert!(
            first
                .apply_url
                .as_deref()
                .unwrap()
                .starts_with(&format!("{url}?utm_source=api"))
        );
        insta::assert_json_snapshot!("himalayas_api", jobs);
    }

    #[test]
    fn location_fallbacks() {
        assert_eq!(
            location(&json!({"locationRestrictions": [], "timezoneRestrictions": [1, 2, -5, 5.5]})),
            "UTC+1, UTC+2, UTC-5, UTC+5.5"
        );
        assert_eq!(location(&json!({})), "Worldwide");
        assert!(eu_eligibility(&location(&json!({"timezoneRestrictions": [0, 1]}))).is_some());
        assert!(eu_eligibility(&location(&json!({"timezoneRestrictions": [8, 10]}))).is_none());
    }

    #[test]
    fn edge_cases() {
        assert!(parse_api(r#"{"jobs":[{"title":"no url"}]}"#).unwrap().is_empty());
        assert!(parse_api(r#"{"totalCount":0}"#).unwrap().is_empty());
        assert!(parse_api("1").is_err());
    }
}
