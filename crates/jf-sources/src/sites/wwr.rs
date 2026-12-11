//! We Work Remotely (spec §3.1): RSS feeds, each fetched once, region EU.
//!
//! Feeds come from `wwr_feeds`. Each `<item>` has `title` ("Company: Title"),
//! `link` (with tracking query), `guid` (the clean job URL), `region`
//! ("Anywhere in the World", "Europe Only", …), `country`, `type` and
//! `description` (HTML, full — no detail page needed).

use crate::html::html_to_text;
use crate::job::{Job, JobSet};
use crate::source::{BoxFuture, CollectCtx, Collected, FetchStop, Source, SourceStatus, fetch_page, finish};
use jf_core::config::Region;
use quick_xml::Reader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::Event;
use std::collections::HashMap;

/// Source key.
pub const KEY: &str = "wwr";

/// Item fields kept.
const FIELDS: &[&str] = &[
    "title",
    "link",
    "guid",
    "region",
    "country",
    "type",
    "description",
    "pubDate",
];

/// The text of an entity reference (`amp`, `#39`, `#x2019`); unknown → kept as is.
fn entity(name: &str) -> String {
    if let Some(num) = name.strip_prefix('#') {
        let code = match num.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => num.parse().ok(),
        };
        return code.and_then(char::from_u32).map(String::from).unwrap_or_default();
    }
    resolve_predefined_entity(name).map_or_else(|| format!("&{name};"), str::to_string)
}

/// The items of an RSS feed as field maps.
fn items(xml: &str) -> Result<Vec<HashMap<String, String>>, String> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    let mut item: Option<HashMap<String, String>> = None;
    let mut current: Option<String> = None;
    loop {
        match reader.read_event().map_err(|e| format!("invalid RSS: {e}"))? {
            Event::Start(e) => {
                let name = e.local_name().as_ref().to_string();
                if name == "item" {
                    item = Some(HashMap::new());
                } else if item.is_some() && e.name().prefix().is_none() && FIELDS.contains(&name.as_str()) {
                    current = Some(name);
                }
            }
            Event::End(e) => {
                let local = e.local_name();
                let name: &str = local.as_ref();
                if name == "item" {
                    out.extend(item.take());
                    current = None;
                } else if current.as_deref().is_some_and(|c| c == name) {
                    current = None;
                }
            }
            Event::Text(t) => {
                if let (Some(map), Some(c)) = (item.as_mut(), current.as_ref()) {
                    map.entry(c.clone()).or_default().push_str(&t.xml10_content());
                }
            }
            Event::CData(t) => {
                if let (Some(map), Some(c)) = (item.as_mut(), current.as_ref()) {
                    map.entry(c.clone()).or_default().push_str(&t.xml10_content());
                }
            }
            Event::GeneralRef(r) => {
                if let (Some(map), Some(c)) = (item.as_mut(), current.as_ref()) {
                    map.entry(c.clone()).or_default().push_str(&entity(&r));
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

/// Split "Company: Title" at the first ": " (no company if none).
pub fn split_title(s: &str) -> (&str, &str) {
    match s.split_once(": ") {
        Some((company, title)) if !company.trim().is_empty() && !title.trim().is_empty() => {
            (company.trim(), title.trim())
        }
        _ => ("", s.trim()),
    }
}

/// Parse a feed.
pub fn parse_feed(xml: &str) -> Result<Vec<Job>, String> {
    if !xml.contains("<rss") {
        return Err("not an RSS feed".into());
    }
    let mut out = Vec::new();
    for it in items(xml)? {
        let get = |k: &str| it.get(k).map_or("", |s| s.trim());
        let url = if get("guid").starts_with("http") {
            get("guid")
        } else {
            get("link")
        };
        if url.is_empty() {
            continue;
        }
        let (company, title) = split_title(get("title"));
        let geo = [get("region"), get("country")]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        let details = [geo.as_str(), get("type")]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        out.push(
            Job::new(KEY, "", url, title)
                .company(company)
                .details(&details)
                .geo(&geo)
                .description(&html_to_text(get("description")))
                .posted(
                    chrono::DateTime::parse_from_rfc2822(get("pubDate"))
                        .ok()
                        .map(|t| t.date_naive()),
                ),
        );
    }
    Ok(out)
}

/// The We Work Remotely source over the configured feeds.
#[derive(Debug, Clone, Default)]
pub struct Wwr {
    /// Feed URLs (`wwr_feeds`).
    pub feeds: Vec<String>,
}

impl Wwr {
    /// Fetch and parse every feed once.
    async fn run(&self, ctx: &CollectCtx<'_>) -> Collected {
        let mut status = SourceStatus::new(KEY);
        let mut jobs = JobSet::new();
        for feed in &self.feeds {
            let body = match fetch_page(ctx, &mut status, feed).await {
                Ok(b) => b,
                Err(FetchStop::Paused(_)) => break,
                Err(FetchStop::Failed) => continue,
            };
            match parse_feed(&body) {
                Ok(found) => {
                    (ctx.log)(format!("{KEY} {}: {}", feed_name(feed), found.len()));
                    for j in found {
                        jobs.add(j);
                    }
                }
                Err(e) => status.error(&e),
            }
        }
        finish(&mut status, &jobs);
        Collected {
            jobs: jobs.into_vec(),
            status,
        }
    }
}

/// A short feed name for log lines: the last path segment without `.rss`.
fn feed_name(url: &str) -> &str {
    let last = url.trim_end_matches('/').rsplit('/').next().unwrap_or(url);
    last.strip_suffix(".rss").unwrap_or(last)
}

impl Source for Wwr {
    fn key(&self) -> &str {
        KEY
    }

    fn region(&self) -> Region {
        Region::Eu
    }

    fn collect<'a>(&'a self, ctx: &'a CollectCtx<'a>) -> BoxFuture<'a, Collected> {
        Box::pin(self.run(ctx))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// The captured feed (plan 4.0).
    const FIXTURE: &str = include_str!("../../../../fixtures/wwr/listing.xml");

    #[test]
    fn parses_fixture() {
        let jobs = parse_feed(FIXTURE).unwrap();
        assert_eq!(jobs.len(), 10);
        let first = &jobs[0];
        assert_eq!(
            first.url,
            "https://weworkremotely.com/remote-jobs/launchdarkly-director-gtm-finance"
        );
        assert_eq!(
            (first.company.as_str(), first.title.as_str()),
            ("LaunchDarkly", "Director, GTM Finance")
        );
        assert_eq!(first.geo, "Anywhere in the World");
        assert_eq!(first.details, "Anywhere in the World · Full-Time");
        let d = first.description.as_ref().unwrap();
        assert!(d.starts_with("Headquarters: Remote - US"), "{d}");
        assert!(!d.contains("&lt;") && !d.contains("<p>"));
        assert!(jobs.iter().any(|j| j.geo == "Europe Only"));
        insta::assert_json_snapshot!("wwr_feed", jobs);
    }

    #[test]
    fn titles_entities_and_errors() {
        assert_eq!(split_title("Acme: PM: Lead"), ("Acme", "PM: Lead"));
        assert_eq!(split_title("Just a title"), ("", "Just a title"));
        assert_eq!(entity("amp"), "&");
        assert_eq!(entity("#x2019"), "\u{2019}");
        assert_eq!(entity("#39"), "'");
        assert_eq!(entity("nbsp"), "&nbsp;");
        let xml = r#"<?xml version="1.0"?><rss><channel><title>x</title><item><title>A &amp; B: PM</title>
            <link>https://weworkremotely.com/remote-jobs/a?utm=1</link><description><![CDATA[<p>Hi</p>]]></description>
            <media:region>no</media:region></item><item><title>no link</title></item></channel></rss>"#;
        let jobs = parse_feed(xml).unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].company, "A & B");
        assert_eq!(jobs[0].url, "https://weworkremotely.com/remote-jobs/a");
        assert_eq!(jobs[0].description.as_deref(), Some("Hi"));
        assert_eq!(jobs[0].geo, "");
        assert!(parse_feed("<html></html>").is_err());
        assert_eq!(
            feed_name("https://weworkremotely.com/categories/remote-product-jobs.rss"),
            "remote-product-jobs"
        );
    }
}
