//! cvbankas.lt (spec §3.1): HTML listing, region LT.
//!
//! Listing `https://www.cvbankas.lt/?keyw={kw}&page={page}` (page from 1).
//! Jobs are the anchors matching `^https?://(www.)?cvbankas.lt/<slug>/(\d+-\d+)/?$`
//! (the number pair is the job key); title = first text chunk, company from
//! the card's secondary heading, details = the other chunks (salary, city,
//! age), salary parsed from them.

use crate::html::{text_chunks, text_chunks_skipping};
use crate::job::Job;
use crate::source::{BoxFuture, CollectCtx, Collected, Source, collect_paged};
use jf_core::config::Region;
use jf_core::salary::parse_salary;
use regex::Regex;
use scraper::{Html, Selector};
use std::sync::LazyLock;

/// Source key.
pub const KEY: &str = "cvbankas";

/// Base URL for resolving relative links.
const BASE: &str = "https://www.cvbankas.lt/";

/// Card widgets whose text is not part of the job: the take-home salary
/// calculator ("Skaičiuoti » Į rankas per mėn.") would otherwise read as a
/// net-salary marker.
const WIDGETS: &[&str] = &["salary_calculate_bl"];

/// Job link pattern; group 1 = job key.
static LINK: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^https?://(?:www\.)?cvbankas\.lt/[^/?#]+/(\d+-\d+)/?$").ok());

/// The listing URL for a keyword and 0-based page.
pub fn listing_url(kw: &str, page: u32) -> String {
    let kw: String = url::form_urlencoded::byte_serialize(kw.as_bytes()).collect();
    format!("{BASE}?keyw={kw}&page={}", page + 1)
}

/// Parse a listing page.
pub fn parse_listing(html: &str) -> Vec<Job> {
    let (Some(link), Ok(anchors), Ok(company_sel)) = (
        LINK.as_ref(),
        Selector::parse("a[href]"),
        Selector::parse(".heading_secondary"),
    ) else {
        return Vec::new();
    };
    let Ok(base) = url::Url::parse(BASE) else {
        return Vec::new();
    };
    let doc = Html::parse_document(html);
    let mut out = Vec::new();
    for a in doc.select(&anchors) {
        let Some(href) = a.value().attr("href") else { continue };
        let Ok(abs) = base.join(href.trim()) else { continue };
        let abs = abs.to_string();
        let Some(key) = link
            .captures(&abs)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string())
        else {
            continue;
        };
        let chunks = text_chunks_skipping(a, WIDGETS);
        let title = chunks.first().cloned().unwrap_or_default();
        let company = a
            .select(&company_sel)
            .next()
            .map(|c| text_chunks(c).join(" "))
            .unwrap_or_default();
        let rest: Vec<&str> = chunks
            .iter()
            .skip(1)
            .map(String::as_str)
            .filter(|c| company.is_empty() || *c != company)
            .collect();
        let salary = parse_salary(&rest.join(" "));
        out.push(
            Job::new(KEY, &key, &abs, &title)
                .company(&company)
                .details(&rest.join(" · "))
                .salary(salary),
        );
    }
    out
}

/// The cvbankas source.
#[derive(Debug, Clone, Copy, Default)]
pub struct Cvbankas;

impl Source for Cvbankas {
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
    const FIXTURE: &str = include_str!("../../../../fixtures/cvbankas/listing.html");

    #[test]
    fn urls() {
        assert_eq!(
            listing_url("projektų vadovas", 0),
            "https://www.cvbankas.lt/?keyw=projekt%C5%B3+vadovas&page=1"
        );
        assert_eq!(listing_url("pm", 1), "https://www.cvbankas.lt/?keyw=pm&page=2");
    }

    #[test]
    fn parses_fixture() {
        let jobs = parse_listing(FIXTURE);
        assert_eq!(jobs.len(), 50);
        assert!(
            jobs.iter()
                .all(|j| j.id.starts_with("cvbankas:") && !j.title.is_empty())
        );
        let first = &jobs[0];
        assert_eq!(first.id, "cvbankas:1-14198416");
        assert_eq!(first.title, "Rinkodaros ir turinio kūrimo specialistas (-ė)");
        assert_eq!(first.company, "MB „TYLOS PROJEKTAI“");
        let sal = first.salary.as_ref().unwrap();
        assert_eq!((sal.lo, sal.hi, sal.net), (1600, 2600, true));
        assert!(
            jobs.iter().all(|j| !j.details.contains("Skaičiuoti")),
            "calculator widget skipped"
        );
        let gross = jobs.iter().find(|j| j.id == "cvbankas:1-14197510").unwrap();
        assert_eq!(
            gross.details,
            "3800-4000 · €/mėn. · Neatskaičius mokesčių · Vilniuje · prieš 3 d."
        );
        assert!(!gross.salary.as_ref().unwrap().net);
        insta::assert_json_snapshot!("cvbankas_listing", jobs);
    }

    #[test]
    fn relative_links_and_slug_title() {
        let html = r#"<a href="/vadybininkas-e-vilniuje/1-555"><img alt=""></a><a href="/apie">Apie</a>
            <a href="https://www.cvbankas.lt/x/1-14198416?utm=1">x</a>"#;
        let jobs = parse_listing(html);
        assert_eq!(jobs.len(), 1, "query string does not match the link pattern");
        assert_eq!(jobs[0].url, "https://www.cvbankas.lt/vadybininkas-e-vilniuje/1-555");
        assert_eq!(jobs[0].title, "vadybininkas e vilniuje");
        assert!(parse_listing("").is_empty());
    }
}
