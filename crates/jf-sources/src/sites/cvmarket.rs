//! cvmarket.lt (spec §3.1): HTML listing, region LT.
//!
//! Listing `https://www.cvmarket.lt/joboffers.php?keyword={kw}&start={offset}`,
//! 25 jobs a page. Jobs are links `<slug>-(\d{6,})`; employer pages
//! (`…-imones-darbo-skelbimai-N`) are skipped. Each job sits in an
//! `<article>` card: title `<h2>`, company `.job-company`, the rest
//! (age, city, salary line) as details.

use crate::card::{CardSite, parse_cards};
use crate::job::Job;
use crate::source::{BoxFuture, CollectCtx, Collected, Source, collect_paged};
use jf_core::config::Region;
use regex::Regex;
use std::sync::LazyLock;

/// Source key.
pub const KEY: &str = "cvmarket";

/// Base URL for resolving relative links.
const BASE: &str = "https://www.cvmarket.lt/";

/// Jobs per listing page.
const STEP: u32 = 25;

/// Job link pattern; group 1 = job number.
static LINK: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^https?://(?:www\.)?cvmarket\.lt/[a-z0-9-]+-(\d{6,})/?$").ok());

/// The listing URL for a keyword and 0-based page.
pub fn listing_url(kw: &str, page: u32) -> String {
    let kw: String = url::form_urlencoded::byte_serialize(kw.as_bytes()).collect();
    format!("{BASE}joboffers.php?keyword={kw}&start={}", page * STEP)
}

/// Parse a listing page.
pub fn parse_listing(html: &str) -> Vec<Job> {
    let Some(link) = LINK.as_ref() else { return Vec::new() };
    parse_cards(
        html,
        &CardSite {
            key: KEY,
            base: BASE,
            link,
            exclude: &["-imones-darbo-skelbimai-"],
            title: "h2",
            company: ".job-company",
        },
    )
}

/// The cvmarket source.
#[derive(Debug, Clone, Copy, Default)]
pub struct Cvmarket;

impl Source for Cvmarket {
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
    const FIXTURE: &str = include_str!("../../../../fixtures/cvmarket/listing.html");

    #[test]
    fn urls() {
        assert_eq!(
            listing_url("projektų vadovas", 0),
            "https://www.cvmarket.lt/joboffers.php?keyword=projekt%C5%B3+vadovas&start=0"
        );
        assert_eq!(
            listing_url("pm", 2),
            "https://www.cvmarket.lt/joboffers.php?keyword=pm&start=50"
        );
    }

    #[test]
    fn parses_fixture() {
        let jobs = parse_listing(FIXTURE);
        assert!(jobs.iter().all(|j| !j.url.contains("imones")));
        let gl = jobs.iter().find(|j| j.id == "cvmarket:2312329").unwrap();
        assert_eq!(gl.title, "GL manager");
        assert_eq!(gl.company, "Etex Group");
        assert_eq!(gl.url, "https://www.cvmarket.lt/gl-manager-vilnius-etex-group-2312329");
        let sal = gl.salary.as_ref().unwrap();
        assert_eq!((sal.lo, sal.hi, sal.net), (5000, 7000, false));
        insta::assert_json_snapshot!("cvmarket_listing", jobs);
    }
}
