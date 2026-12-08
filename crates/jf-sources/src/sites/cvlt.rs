//! cv.lt (spec §3.1): HTML listing, region LT.
//!
//! Listing `https://www.cv.lt/jobs?keyword={kw}&start={offset}`, 25 jobs a
//! page. Jobs are links `<slug>-(\d{7,})`; employer pages
//! (`…-imones-darbo-skelbimai-N`) are skipped. The link holds only the
//! title (`h2.job-title`); company `.job-company`, city, salary and age are
//! elsewhere in the `<article>` card.

use crate::card::{CardSite, parse_cards};
use crate::job::Job;
use crate::source::{BoxFuture, CollectCtx, Collected, Source, collect_paged};
use jf_core::config::Region;
use regex::Regex;
use std::sync::LazyLock;

/// Source key.
pub const KEY: &str = "cvlt";

/// Base URL for resolving relative links.
const BASE: &str = "https://www.cv.lt/";

/// Jobs per listing page.
const STEP: u32 = 25;

/// Job link pattern; group 1 = job number.
static LINK: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^https?://(?:www\.)?cv\.lt/[a-z0-9-]+-(\d{7,})/?$").ok());

/// The listing URL for a keyword and 0-based page.
pub fn listing_url(kw: &str, page: u32) -> String {
    let kw: String = url::form_urlencoded::byte_serialize(kw.as_bytes()).collect();
    format!("{BASE}jobs?keyword={kw}&start={}", page * STEP)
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
            title: ".job-title",
            company: ".job-company",
        },
    )
}

/// The cv.lt source.
#[derive(Debug, Clone, Copy, Default)]
pub struct Cvlt;

impl Source for Cvlt {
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
    const FIXTURE: &str = include_str!("../../../../fixtures/cvlt/listing.html");

    #[test]
    fn urls() {
        assert_eq!(
            listing_url("vadovas", 1),
            "https://www.cv.lt/jobs?keyword=vadovas&start=25"
        );
    }

    #[test]
    fn parses_fixture() {
        let jobs = parse_listing(FIXTURE);
        assert!(!jobs.is_empty());
        assert!(jobs.iter().all(|j| !j.url.contains("imones")));
        let first = &jobs[0];
        assert_eq!(first.id, "cvlt:428808960");
        assert_eq!(first.title, "Mėsininkas (-ė), Margirio g. 2A, Ringaudai");
        assert_eq!(first.company, "IKI");
        let sal = first.salary.as_ref().unwrap();
        assert_eq!((sal.lo, sal.hi, sal.net), (1440, 1640, false));
        assert!(first.details.contains("Kaunas"));
        insta::assert_json_snapshot!("cvlt_listing", jobs);
    }
}
