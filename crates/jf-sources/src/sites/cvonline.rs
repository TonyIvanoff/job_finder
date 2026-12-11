//! cvonline.lt (spec §3.1, D33): Next.js page, region LT.
//!
//! Listing `https://www.cvonline.lt/lt/search?keywords%5B0%5D={kw}&offset={offset}`,
//! 20 jobs a page. The jobs are in the page's `__NEXT_DATA__` JSON at
//! `props.pageProps.searchResults.vacancies[]`: `id`, `positionTitle`,
//! `employerName`, `salaryFrom`/`salaryTo` (EUR gross a month, or an hour
//! when `hourlySalary` or the amount is below 100), `publishDate`,
//! `remoteWorkType` and `positionContent` — the full description text, so
//! no detail page is needed. Job URL `https://www.cvonline.lt/lt/vacancy/{id}`.

use crate::job::{Job, iso_date};
use crate::source::{BoxFuture, CollectCtx, Collected, Source, collect_paged};
use jf_core::config::Region;
use jf_core::salary::{RawSalary, SalaryPeriod, api_number};
use scraper::{Html, Selector};
use serde_json::Value;

/// Source key.
pub const KEY: &str = "cvonline";

/// Jobs per listing page.
const STEP: u32 = 20;

/// A monthly salary below this is really hourly.
const HOURLY_BELOW: f64 = 100.0;

/// The listing URL for a keyword and 0-based page.
pub fn listing_url(kw: &str, page: u32) -> String {
    let kw: String = url::form_urlencoded::byte_serialize(kw.as_bytes()).collect();
    format!(
        "https://www.cvonline.lt/lt/search?keywords%5B0%5D={kw}&offset={}",
        page * STEP
    )
}

/// The job page URL.
pub fn job_url(id: &str) -> String {
    format!("https://www.cvonline.lt/lt/vacancy/{id}")
}

/// The page's `__NEXT_DATA__` JSON, if any.
fn next_data(html: &str) -> Option<Value> {
    let sel = Selector::parse("script#__NEXT_DATA__").ok()?;
    let doc = Html::parse_document(html);
    let text: String = doc.select(&sel).next()?.text().collect();
    serde_json::from_str(&text).ok()
}

/// A string field (numbers written out; missing → empty).
fn field(v: &Value, name: &str) -> String {
    match v.get(name) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// The salary of a vacancy (EUR, gross).
fn salary(v: &Value) -> Option<RawSalary> {
    let from = v.get("salaryFrom").and_then(api_number);
    let to = v.get("salaryTo").and_then(api_number);
    let (lo, hi) = match (from, to) {
        (None, None) => return None,
        (lo, hi) => (lo.or(hi)?, hi.or(lo)?),
    };
    let hourly = v.get("hourlySalary").and_then(Value::as_bool).unwrap_or(false) || hi < HOURLY_BELOW;
    let whole = |x: f64| x.round().clamp(0.0, f64::from(u32::MAX)) as u32;
    Some(RawSalary {
        lo: whole(lo),
        hi: whole(hi),
        net: false,
        period: if hourly {
            SalaryPeriod::Hour
        } else {
            SalaryPeriod::Month
        },
        currency: Some("EUR".to_string()),
    })
}

/// Parse a listing page.
pub fn parse_listing(html: &str) -> Vec<Job> {
    let Some(data) = next_data(html) else { return Vec::new() };
    let Some(items) = data
        .pointer("/props/pageProps/searchResults/vacancies")
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for v in items {
        let id = field(v, "id");
        if id.is_empty() {
            continue;
        }
        let mut details = Vec::new();
        match field(v, "remoteWorkType").as_str() {
            "FULLY_REMOTE" => details.push("Remote"),
            "HYBRID" => details.push("Hybrid"),
            _ => {}
        }
        let date = field(v, "publishDate");
        let date = date.get(..10).unwrap_or("");
        if !date.is_empty() {
            details.push(date);
        }
        out.push(
            Job::new(KEY, &id, &job_url(&id), &field(v, "positionTitle"))
                .company(&field(v, "employerName"))
                .details(&details.join(" · "))
                .description(&field(v, "positionContent"))
                .salary(salary(v))
                .posted(iso_date(date)),
        );
    }
    out
}

/// The cvonline source.
#[derive(Debug, Clone, Copy, Default)]
pub struct Cvonline;

impl Source for Cvonline {
    fn key(&self) -> &str {
        KEY
    }

    fn region(&self) -> Region {
        Region::Lt
    }

    fn collect<'a>(&'a self, ctx: &'a CollectCtx<'a>) -> BoxFuture<'a, Collected> {
        Box::pin(collect_paged(KEY, ctx, listing_url, parse_listing))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// The captured listing (plan 4.0).
    const FIXTURE: &str = include_str!("../../../../fixtures/cvonline/listing.html");

    #[test]
    fn urls() {
        assert_eq!(
            listing_url("vadovas", 1),
            "https://www.cvonline.lt/lt/search?keywords%5B0%5D=vadovas&offset=20"
        );
    }

    #[test]
    fn parses_fixture() {
        let jobs = parse_listing(FIXTURE);
        assert_eq!(jobs.len(), 10);
        let first = &jobs[0];
        assert_eq!(first.id, "cvonline:1685784");
        assert_eq!(first.url, "https://www.cvonline.lt/lt/vacancy/1685784");
        assert_eq!(first.title, "Procurement Project Manager");
        assert_eq!(first.company, "Švyturys-Utenos alus, UAB");
        assert_eq!(first.details, "Hybrid · 2026-11-26");
        assert!(
            first
                .description
                .as_ref()
                .unwrap()
                .starts_with("The Procurement Project Manager")
        );
        let sal = first.salary.as_ref().unwrap();
        assert_eq!((sal.lo, sal.hi, sal.period), (2800, 3500, SalaryPeriod::Month));
        let hourly = jobs.iter().find(|j| j.id == "cvonline:1689121").unwrap();
        assert_eq!(hourly.salary.as_ref().unwrap().period, SalaryPeriod::Hour);
        let decimals = jobs.iter().find(|j| j.id == "cvonline:1678760").unwrap();
        assert_eq!(decimals.salary.as_ref().unwrap().lo, 4959);
        insta::assert_json_snapshot!("cvonline_listing", jobs);
    }

    #[test]
    fn missing_data() {
        assert!(parse_listing("<html></html>").is_empty());
        assert!(parse_listing(r#"<script id="__NEXT_DATA__">{"props":{}}</script>"#).is_empty());
        let one = r#"<script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"searchResults":
            {"vacancies":[{"id":5,"positionTitle":"PM"},{"positionTitle":"no id"}]}}}}</script>"#;
        let jobs = parse_listing(one);
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].salary, None);
    }
}
