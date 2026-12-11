//! LinkedIn public guest search (spec §3.1, §3.3): HTML, no login.
//!
//! Two sources share this module: `linkedin` (region LT, location
//! `linkedin_location`) and `linkedin_eu` (region EU, location
//! `linkedin_eu_location` + the Remote filter `f_WT=2`). Listing
//! `https://www.linkedin.com/jobs-guest/jobs/api/seeMoreJobPostings/search?keywords={kw}&location={loc}&f_TPR=r604800&start={offset}`,
//! 10 jobs a page, past week only. Keywords are sent in OR-groups of
//! `linkedin_combine_keywords` (`"a" OR "b" OR …`; 0 = one by one) to save
//! requests. Cards: id from `/jobs/view/…(\d{6,})`, title, company,
//! location, salary info, `<time datetime>`; canonical URL
//! `https://www.linkedin.com/jobs/view/{num}/`.

use crate::card::select_text;
use crate::job::{Job, iso_date};
use crate::source::{BoxFuture, CollectCtx, Collected, Source, collect_paged};
use jf_core::config::Region;
use jf_core::salary::parse_salary;
use regex::Regex;
use scraper::{Html, Selector};
use std::sync::LazyLock;

/// Source key of the Lithuanian search.
pub const KEY: &str = "linkedin";
/// Source key of the remote-EU search.
pub const KEY_EU: &str = "linkedin_eu";

/// Jobs per listing page.
const STEP: u32 = 10;

/// Job id in a job link.
static JOB_LINK: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"/jobs/view/[^?#]*?(\d{6,})/?(?:[?#]|$)").ok());

/// Job id in a card's `data-entity-urn`.
static URN: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"jobPosting:(\d{6,})$").ok());

/// Keywords grouped for LinkedIn: groups of `n` as `"a" OR "b"`; `n` ≤ 1
/// (0 = off) keeps them one by one. Quotes inside keywords are dropped.
pub fn group_keywords(keywords: &[String], n: u32) -> Vec<String> {
    let kws: Vec<String> = keywords
        .iter()
        .map(|k| k.replace('"', " ").split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|k| !k.is_empty())
        .collect();
    if n <= 1 {
        return kws;
    }
    kws.chunks(n as usize)
        .map(|c| match c {
            [one] => one.clone(),
            many => many.iter().map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(" OR "),
        })
        .collect()
}

/// The canonical job URL.
pub fn job_url(num: &str) -> String {
    format!("https://www.linkedin.com/jobs/view/{num}/")
}

/// The detail page URL (spec §3.1; parsed in task 4.3).
pub fn detail_url(num: &str) -> String {
    format!("https://www.linkedin.com/jobs-guest/jobs/api/jobPosting/{num}")
}

/// Parse a listing page.
pub fn parse_listing(html: &str, key: &str) -> Vec<Job> {
    let (Some(link_re), Some(urn_re), Ok(cards), Ok(link_sel)) = (
        JOB_LINK.as_ref(),
        URN.as_ref(),
        Selector::parse(".base-search-card, .job-search-card"),
        Selector::parse("a[href]"),
    ) else {
        return Vec::new();
    };
    let doc = Html::parse_document(html);
    let mut out = Vec::new();
    for card in doc.select(&cards) {
        let from_link = |href: &str| {
            link_re
                .captures(href)
                .and_then(|c| c.get(1))
                .map(|m| m.as_str().to_string())
        };
        let num = card
            .value()
            .attr("href")
            .and_then(from_link)
            .or_else(|| {
                card.select(&link_sel)
                    .find_map(|a| a.value().attr("href").and_then(from_link))
            })
            .or_else(|| {
                card.value()
                    .attr("data-entity-urn")
                    .and_then(|u| urn_re.captures(u))
                    .and_then(|c| c.get(1))
                    .map(|m| m.as_str().to_string())
            });
        let Some(num) = num else { continue };
        let mut title = select_text(card, ".base-search-card__title");
        if title.is_empty() {
            title = select_text(card, ".sr-only");
        }
        let location = select_text(card, ".job-search-card__location");
        let salary_text = select_text(card, ".job-search-card__salary-info");
        let date = Selector::parse("time[datetime]")
            .ok()
            .and_then(|s| card.select(&s).next())
            .and_then(|t| t.value().attr("datetime"))
            .unwrap_or("")
            .to_string();
        let details: Vec<&str> = [location.as_str(), salary_text.as_str(), date.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect();
        out.push(
            Job::new(key, &num, &job_url(&num), &title)
                .company(&select_text(card, ".base-search-card__subtitle"))
                .details(&details.join(" · "))
                .geo(&location)
                .salary(parse_salary(&salary_text))
                .posted(iso_date(&date)),
        );
    }
    out
}

/// A LinkedIn search source.
#[derive(Debug, Clone)]
pub struct Linkedin {
    /// `linkedin` or `linkedin_eu`.
    key: &'static str,
    /// Search location.
    location: String,
    /// Remote filter on (`f_WT=2`).
    remote: bool,
    /// Keywords per OR-group (0 = off).
    combine: u32,
}

impl Linkedin {
    /// The Lithuanian search (`linkedin_location`, `linkedin_combine_keywords`).
    pub fn lt(location: &str, combine: u32) -> Self {
        Self {
            key: KEY,
            location: location.to_string(),
            remote: false,
            combine,
        }
    }

    /// The remote-EU search (`linkedin_eu_location`, `linkedin_combine_keywords`).
    pub fn eu(location: &str, combine: u32) -> Self {
        Self {
            key: KEY_EU,
            location: location.to_string(),
            remote: true,
            combine,
        }
    }

    /// The listing URL for a keyword (group) and 0-based page.
    pub fn listing_url(&self, kw: &str, page: u32) -> String {
        let enc = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
        let remote = if self.remote { "&f_WT=2" } else { "" };
        format!(
            "https://www.linkedin.com/jobs-guest/jobs/api/seeMoreJobPostings/search?keywords={}&location={}{remote}&f_TPR=r604800&start={}",
            enc(kw),
            enc(&self.location),
            page * STEP
        )
    }

    /// Collect over the keyword groups.
    async fn run(&self, ctx: &CollectCtx<'_>) -> Collected {
        let groups = group_keywords(ctx.keywords, self.combine);
        let grouped = CollectCtx {
            keywords: &groups,
            ..*ctx
        };
        collect_paged(
            self.key,
            &grouped,
            |kw, page| self.listing_url(kw, page),
            |body| parse_listing(body, self.key),
        )
        .await
    }
}

impl Source for Linkedin {
    fn key(&self) -> &str {
        self.key
    }

    fn region(&self) -> Region {
        if self.remote { Region::Eu } else { Region::Lt }
    }

    fn collect<'a>(&'a self, ctx: &'a CollectCtx<'a>) -> BoxFuture<'a, Collected> {
        Box::pin(self.run(ctx))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// The captured listings (plan 4.0).
    const FIXTURE: &str = include_str!("../../../../fixtures/linkedin/listing.html");
    /// The captured remote-EU listing.
    const FIXTURE_EU: &str = include_str!("../../../../fixtures/linkedin_eu/listing.html");

    /// Owned keywords.
    fn kws(s: &[&str]) -> Vec<String> {
        s.iter().map(|k| (*k).to_string()).collect()
    }

    #[test]
    fn groups() {
        let k = kws(&["project manager", "pm", "\"cto\"", " ", "head of it", "coo"]);
        assert_eq!(
            group_keywords(&k, 4),
            ["\"project manager\" OR \"pm\" OR \"cto\" OR \"head of it\"", "coo"]
        );
        assert_eq!(
            group_keywords(&k, 0),
            ["project manager", "pm", "cto", "head of it", "coo"]
        );
        assert_eq!(group_keywords(&k, 1).len(), 5);
        assert!(group_keywords(&[], 4).is_empty());
    }

    #[test]
    fn urls() {
        let lt = Linkedin::lt("Lithuania", 4);
        assert_eq!(
            lt.listing_url("manager", 0),
            "https://www.linkedin.com/jobs-guest/jobs/api/seeMoreJobPostings/search?keywords=manager&location=Lithuania&f_TPR=r604800&start=0"
        );
        let eu = Linkedin::eu("European Union", 4);
        assert_eq!(
            eu.listing_url("\"a\" OR \"b\"", 2),
            "https://www.linkedin.com/jobs-guest/jobs/api/seeMoreJobPostings/search?keywords=%22a%22+OR+%22b%22&location=European+Union&f_WT=2&f_TPR=r604800&start=20"
        );
        assert_eq!((lt.region(), eu.region()), (Region::Lt, Region::Eu));
        assert_eq!((lt.key(), eu.key()), (KEY, KEY_EU));
        assert_eq!(
            detail_url("4496665425"),
            "https://www.linkedin.com/jobs-guest/jobs/api/jobPosting/4496665425"
        );
    }

    #[test]
    fn parses_fixtures() {
        let jobs = parse_listing(FIXTURE, KEY);
        assert_eq!(jobs.len(), 10);
        let first = &jobs[0];
        assert_eq!(first.id, "linkedin:4496665425");
        assert_eq!(first.url, "https://www.linkedin.com/jobs/view/4496665425/");
        assert_eq!(first.title, "Engineering Manager (SYNCHRO+)");
        assert_eq!(first.company, "Bentley Systems");
        assert_eq!(first.geo, "Kaunas, Kaunas, Lithuania");
        assert_eq!(first.details, "Kaunas, Kaunas, Lithuania · 2026-12-01");
        insta::assert_json_snapshot!("linkedin_listing", jobs);
        let eu = parse_listing(FIXTURE_EU, KEY_EU);
        assert_eq!(eu.len(), 10);
        assert!(eu.iter().all(|j| j.id.starts_with("linkedin_eu:")));
        insta::assert_json_snapshot!("linkedin_eu_listing", eu);
    }

    #[test]
    fn card_variants() {
        let html = r#"
            <a class="base-card base-search-card" href="https://www.linkedin.com/jobs/view/pm-at-x-1234567?trk=1">
              <h3 class="base-search-card__title">PM</h3><h4 class="base-search-card__subtitle">X</h4>
              <span class="job-search-card__salary-info">€3,000 - €4,000</span></a>
            <div class="base-search-card" data-entity-urn="urn:li:jobPosting:7654321"><span class="sr-only">Lead</span></div>
            <div class="base-search-card"><h3 class="base-search-card__title">No id</h3></div>"#;
        let jobs = parse_listing(html, KEY);
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].id, "linkedin:1234567");
        assert_eq!(jobs[0].salary.as_ref().unwrap().lo, 3000);
        assert_eq!(
            (jobs[1].id.as_str(), jobs[1].title.as_str()),
            ("linkedin:7654321", "Lead")
        );
    }
}
