//! The user's own job portals (spec §3.2): page parsing (automatic job-link
//! detection, RSS/Atom), the portal source used in scans, the "Test" check
//! and the rules for adding a portal.
//!
//! Portals are fetched only through the SSRF-guarded client
//! ([`ReqwestFetcher::for_portals`](jf_net::fetch::ReqwestFetcher::for_portals))
//! and only where the site's `robots.txt` allows it.

use crate::html::{html_to_text, text_chunks};
use crate::job::{Job, JobSet};
use crate::source::{
    BoxFuture, CollectCtx, Collected, FetchStop, Source, SourceState, SourceStatus, fetch_page, finish,
};
use jf_core::config::{CustomSource, Region};
use jf_core::settings::{MAX_PORTALS, MAX_SOURCE_ID, MAX_SOURCE_NAME, MAX_SOURCE_PATTERN};
use jf_core::text::norm;
use jf_net::retry::{PoliteClient, PoliteError};
use jf_net::robots::RobotsChecker;
use jf_net::ssrf::{HostResolver, check_portal_url, check_url_syntax};
use scraper::{Html, Selector};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Marks where the search word goes in a portal URL.
pub const KW: &str = "{kw}";

/// Keyword used by "Test" when the user has none (spec §3.2).
pub const TEST_KEYWORD: &str = "manager";

/// Sample jobs shown by "Test".
pub const MAX_SAMPLES: usize = 8;

/// Shortest link text kept by auto-detection.
const MIN_LINK_TEXT: usize = 8;

/// Links a detected group needs.
const MIN_GROUP: usize = 3;

/// Bonus for a job-related first path segment.
const JOB_SEGMENT_BONUS: usize = 8;

/// Navigation link texts (normalised: lowercase, no diacritics), EN + LT.
const NAV_WORDS: &[&str] = &[
    "home",
    "login",
    "log in",
    "sign in",
    "register",
    "about",
    "contact",
    "privacy",
    "cookies",
    "terms",
    "next",
    "previous",
    "more",
    "search",
    "menu",
    "blog",
    "faq",
    "help",
    "pradzia",
    "prisijungti",
    "registruotis",
    "kontaktai",
    "apie",
    "daugiau",
    "kitas",
    "ankstesnis",
    "paieska",
];

/// Job-related path words (spec §3.2 step 4).
const JOB_WORDS: &[&str] = &[
    "job", "vacanc", "vakans", "darbas", "darbo", "skelbim", "career", "karjer", "position", "opening", "offer",
    "pasiulym", "work", "praca", "stelle", "ilmoitus", "rabota", "vakansij",
];

/// What a portal page is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PageKind {
    /// An HTML page; jobs from its links.
    Html,
    /// An RSS or Atom feed.
    Rss,
}

/// A parsed portal page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalPage {
    /// HTML or feed.
    pub kind: PageKind,
    /// The link pattern used or detected (HTML only).
    pub pattern: Option<String>,
    /// The jobs found, de-duplicated.
    pub jobs: Vec<Job>,
}

/// The source key of a portal's jobs: `custom_<id>` (D38).
pub fn portal_key(id: &str) -> String {
    format!("custom_{id}")
}

/// The URL for one keyword: `{kw}` replaced by the encoded keyword.
pub fn portal_url(template: &str, kw: &str) -> String {
    let enc: String = url::form_urlencoded::byte_serialize(kw.as_bytes()).collect();
    template.replace(KW, &enc)
}

/// Whether a body is an RSS/Atom feed (spec §3.2).
pub fn is_feed(body: &str) -> bool {
    let b = body.trim_start_matches('\u{feff}').trim_start();
    let head: String = b.chars().take(1024).collect();
    if b.starts_with("<?xml") {
        head.contains("<rss") || head.contains("<feed")
    } else {
        b.starts_with("<rss") || b.starts_with("<feed")
    }
}

/// Jobs from an RSS/Atom feed: title, link, description (used as the full
/// description).
pub fn parse_feed(body: &str, site: &str) -> Result<Vec<Job>, String> {
    let feed = feed_rs::parser::parse(body.as_bytes()).map_err(|e| format!("invalid feed: {e}"))?;
    let mut set = JobSet::new();
    for e in feed.entries {
        let Some(link) = e
            .links
            .iter()
            .find(|l| l.rel.as_deref().is_none_or(|r| r == "alternate"))
            .or(e.links.first())
        else {
            continue;
        };
        if !link.href.starts_with("http") {
            continue;
        }
        let title = e.title.map(|t| html_to_text(&t.content)).unwrap_or_default();
        let desc = e
            .content
            .and_then(|c| c.body)
            .or_else(|| e.summary.map(|s| s.content))
            .map(|d| html_to_text(&d))
            .unwrap_or_default();
        set.add(Job::new(site, "", &link.href, &title).description(&desc));
    }
    Ok(set.into_vec())
}

/// A host without a leading `www.`, lowercase.
fn bare_host(u: &url::Url) -> Option<String> {
    let h = u.host_str()?.to_ascii_lowercase();
    Some(h.strip_prefix("www.").map(str::to_string).unwrap_or(h))
}

/// Whether a link text is navigation (spec §3.2 step 3).
fn is_nav_text(text: &str) -> bool {
    let t = norm(text);
    let t = t.trim();
    let words: Vec<&str> = t.split_whitespace().collect();
    NAV_WORDS
        .iter()
        .any(|w| t == *w || (words.len() <= 3 && (t.starts_with(&format!("{w} ")) || words.first() == Some(w))))
}

/// Whether a path looks like one job: 3+ digits in a row or `word-word-word`.
fn is_deep(path: &str) -> bool {
    let mut digits = 0;
    for c in path.chars() {
        digits = if c.is_ascii_digit() { digits + 1 } else { 0 };
        if digits >= 3 {
            return true;
        }
    }
    path.split('/').any(|seg| {
        let parts: Vec<&str> = seg.split('-').collect();
        parts.len() >= 3
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.chars().all(char::is_alphanumeric))
    })
}

/// One same-site link: absolute URL, path, text chunks.
struct Link {
    /// Absolute URL without fragment.
    url: String,
    /// URL path.
    path: String,
    /// Text pieces of the anchor.
    chunks: Vec<String>,
}

/// The job links of an HTML page (spec §3.2, 6 steps). With `pattern`, the
/// links containing it; without, the best group by first path segment.
/// Returns the pattern (given or detected) and the jobs.
pub fn detect_job_links(html: &str, page_url: &str, pattern: Option<&str>, site: &str) -> (Option<String>, Vec<Job>) {
    let pattern = pattern.map(str::trim).filter(|p| !p.is_empty());
    let (Ok(page), Ok(sel)) = (url::Url::parse(page_url), Selector::parse("a[href]")) else {
        return (None, Vec::new());
    };
    let host = bare_host(&page);
    let mut page_clean = page.clone();
    page_clean.set_fragment(None);
    let doc = Html::parse_document(html);
    // 1. Same-site links, not the page itself.
    let mut links = Vec::new();
    for a in doc.select(&sel) {
        let Some(href) = a.value().attr("href") else { continue };
        let Ok(mut u) = page.join(href.trim()) else { continue };
        if !matches!(u.scheme(), "http" | "https") || bare_host(&u) != host {
            continue;
        }
        u.set_fragment(None);
        if u == page_clean {
            continue;
        }
        links.push(Link {
            path: u.path().to_string(),
            url: u.to_string(),
            chunks: text_chunks(a),
        });
    }
    let (pattern, chosen): (Option<String>, Vec<Link>) = if let Some(p) = pattern {
        // 2. With a pattern: links containing it.
        (
            Some(p.to_string()),
            links.into_iter().filter(|l| l.url.contains(p)).collect(),
        )
    } else {
        // 3. Drop short and navigation texts.
        let kept = links.into_iter().filter(|l| {
            let text = l.chunks.join(" ");
            text.chars().count() >= MIN_LINK_TEXT && !is_nav_text(&text)
        });
        // 4. Group by first path segment and score.
        let mut groups: BTreeMap<String, Vec<Link>> = BTreeMap::new();
        for l in kept {
            let seg = l
                .path
                .trim_start_matches('/')
                .split('/')
                .next()
                .unwrap_or("")
                .to_string();
            if !seg.is_empty() {
                groups.entry(seg).or_default().push(l);
            }
        }
        let score = |seg: &str, ls: &[Link]| {
            let s = seg.to_lowercase();
            let bonus = if JOB_WORDS.iter().any(|w| s.contains(w)) {
                JOB_SEGMENT_BONUS
            } else {
                0
            };
            ls.len() + ls.iter().filter(|l| is_deep(&l.path)).count() + bonus
        };
        // 5. The best group with at least three links.
        let best = groups
            .into_iter()
            .filter(|(_, ls)| ls.len() >= MIN_GROUP)
            .max_by_key(|(seg, ls)| score(seg, ls));
        match best {
            Some((seg, ls)) => (Some(format!("/{seg}/")), ls),
            None => return (None, Vec::new()),
        }
    };
    // 6. Title = first chunk, details = the rest.
    let mut set = JobSet::new();
    for l in chosen {
        let title = l.chunks.first().cloned().unwrap_or_default();
        let details = l.chunks.iter().skip(1).cloned().collect::<Vec<_>>().join(" · ");
        set.add(Job::new(site, "", &l.url, &title).details(&details));
    }
    (pattern, set.into_vec())
}

/// Parse a fetched portal page: a feed, or HTML with link detection.
pub fn parse_portal_page(body: &str, page_url: &str, pattern: Option<&str>, site: &str) -> Result<PortalPage, String> {
    if is_feed(body) {
        return Ok(PortalPage {
            kind: PageKind::Rss,
            pattern: None,
            jobs: parse_feed(body, site)?,
        });
    }
    let (pattern, jobs) = detect_job_links(body, page_url, pattern, site);
    Ok(PortalPage {
        kind: PageKind::Html,
        pattern,
        jobs,
    })
}

/// Why a portal test or add failed. `code()` gives the UI code.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PortalError {
    /// Not an allowed URL (scheme, local or private address).
    #[error("bad URL: {0}")]
    BadUrl(String),
    /// The site's robots.txt forbids the page.
    #[error("blocked by the site's robots.txt")]
    RobotsBlocked,
    /// The page loaded but no job links or feed items were found.
    #[error("no jobs found")]
    NoJobsFound,
    /// The page could not be loaded.
    #[error("loading error: {0}")]
    LoadError(String),
    /// "Add" without a successful test of the same URL.
    #[error("test the portal first")]
    NotTested,
    /// Already 30 portals.
    #[error("at most {MAX_PORTALS} portals")]
    TooMany,
    /// The same URL is already a portal.
    #[error("this portal is already in the list")]
    Exists,
    /// The pattern is too long.
    #[error("pattern longer than {MAX_SOURCE_PATTERN} characters")]
    PatternTooLong,
}

impl PortalError {
    /// Stable error code for the UI.
    pub fn code(&self) -> &'static str {
        match self {
            Self::BadUrl(_) => "BAD_URL",
            Self::RobotsBlocked => "ROBOTS_BLOCKED",
            Self::NoJobsFound => "NO_JOBS_FOUND",
            Self::LoadError(_) => "LOAD_ERROR",
            Self::NotTested => "NOT_TESTED",
            Self::TooMany => "TOO_MANY_PORTALS",
            Self::Exists => "PORTAL_EXISTS",
            Self::PatternTooLong => "PATTERN_TOO_LONG",
        }
    }
}

/// A sample job shown after a test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Sample {
    /// Title.
    pub title: String,
    /// Job URL (opened via `open_target`).
    pub url: String,
}

/// A successful portal test (spec §3.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TestReport {
    /// The tested URL template (as entered, trimmed).
    pub url: String,
    /// Jobs found.
    pub found: usize,
    /// HTML or RSS.
    pub kind: PageKind,
    /// Detected or given link pattern (filled into the form).
    pub pattern: Option<String>,
    /// Up to [`MAX_SAMPLES`] jobs.
    pub samples: Vec<Sample>,
}

/// The keyword a test uses: the user's first keyword, else "manager".
pub fn test_keyword(keywords: &[String]) -> &str {
    keywords
        .iter()
        .map(|k| k.trim())
        .find(|k| !k.is_empty())
        .unwrap_or(TEST_KEYWORD)
}

/// Test a portal (spec §3.2): SSRF check (syntax + DNS), robots.txt, fetch
/// with `keyword`, parse. `client` must use the portal fetcher.
pub async fn test_portal(
    client: &PoliteClient,
    robots: &RobotsChecker,
    resolver: &dyn HostResolver,
    template: &str,
    pattern: Option<&str>,
    keyword: &str,
) -> Result<TestReport, PortalError> {
    let template = template.trim();
    let page_url = portal_url(template, keyword);
    check_portal_url(&page_url, resolver)
        .await
        .map_err(|e| PortalError::BadUrl(e.to_string()))?;
    match robots.allowed(&page_url).await {
        Ok(true) => {}
        Ok(false) => return Err(PortalError::RobotsBlocked),
        Err(e) => return Err(PortalError::LoadError(e.to_string())),
    }
    let resp = client
        .get(&page_url)
        .await
        .map_err(|e| PortalError::LoadError(e.to_string()))?;
    if !resp.is_success() {
        return Err(PortalError::LoadError(format!("HTTP {}", resp.status)));
    }
    let page = parse_portal_page(&resp.body, &page_url, pattern, "test").map_err(PortalError::LoadError)?;
    if page.jobs.is_empty() {
        return Err(PortalError::NoJobsFound);
    }
    Ok(TestReport {
        url: template.to_string(),
        found: page.jobs.len(),
        kind: page.kind,
        pattern: page.pattern,
        samples: page
            .jobs
            .iter()
            .take(MAX_SAMPLES)
            .map(|j| Sample {
                title: j.title.clone(),
                url: j.url.clone(),
            })
            .collect(),
    })
}

/// What the user enters to add a portal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalDraft {
    /// Name; blank → the hostname.
    pub name: String,
    /// Search URL (`{kw}` optional).
    pub url: String,
    /// Link pattern; blank → auto-detect.
    pub pattern: String,
    /// Region.
    pub region: Region,
}

/// A new portal id: the host's letters and digits (no `www.`, no TLD),
/// ≤12 chars, made unique with a number.
pub fn new_portal_id(host: &str, existing: &[CustomSource]) -> String {
    let h = host.strip_prefix("www.").unwrap_or(host);
    let main = h.rsplit_once('.').map_or(h, |(m, _)| m);
    let mut base: String = main
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .take(MAX_SOURCE_ID)
        .collect();
    if base.is_empty() {
        base = "portal".to_string();
    }
    let taken = |id: &str| existing.iter().any(|s| s.id == id);
    if !taken(&base) {
        return base;
    }
    (2..)
        .map(|n| {
            let suffix = n.to_string();
            let keep = MAX_SOURCE_ID.saturating_sub(suffix.len());
            format!("{}{suffix}", base.chars().take(keep).collect::<String>())
        })
        .find(|id| !taken(id))
        .unwrap_or(base)
}

/// Add a portal (spec §3.2): allowed only after a successful test of the
/// same URL (`tested_url`); ≤30 portals; no duplicate URL; name defaults to
/// the hostname and is cut to 40 chars; pattern ≤80 chars. New portals are
/// enabled.
pub fn add_portal(
    existing: &[CustomSource],
    draft: &PortalDraft,
    tested_url: Option<&str>,
) -> Result<CustomSource, PortalError> {
    let url = draft.url.trim();
    if tested_url.map(str::trim) != Some(url) {
        return Err(PortalError::NotTested);
    }
    let parsed = check_url_syntax(&portal_url(url, TEST_KEYWORD)).map_err(|e| PortalError::BadUrl(e.to_string()))?;
    if existing.len() >= MAX_PORTALS {
        return Err(PortalError::TooMany);
    }
    if existing.iter().any(|s| s.url.trim() == url) {
        return Err(PortalError::Exists);
    }
    let pattern = draft.pattern.trim();
    if pattern.chars().count() > MAX_SOURCE_PATTERN {
        return Err(PortalError::PatternTooLong);
    }
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    let name = Some(draft.name.trim())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| host.strip_prefix("www.").unwrap_or(&host));
    Ok(CustomSource {
        id: new_portal_id(&host, existing),
        name: name.chars().take(MAX_SOURCE_NAME).collect(),
        url: url.to_string(),
        pattern: (!pattern.is_empty()).then(|| pattern.to_string()),
        region: draft.region,
        enabled: true,
    })
}

/// A user's portal as a scan source.
pub struct PortalSource {
    /// The portal settings.
    portal: CustomSource,
    /// `custom_<id>`.
    key: String,
    /// Client over the SSRF-guarded fetcher.
    client: Arc<PoliteClient>,
    /// robots.txt checker over the same client.
    robots: Arc<RobotsChecker>,
}

impl std::fmt::Debug for PortalSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PortalSource")
            .field("portal", &self.portal)
            .finish_non_exhaustive()
    }
}

impl PortalSource {
    /// A source for `portal`, fetching through `client` (portal fetcher).
    pub fn new(portal: CustomSource, client: Arc<PoliteClient>, robots: Arc<RobotsChecker>) -> Self {
        Self {
            key: portal_key(&portal.id),
            portal,
            client,
            robots,
        }
    }

    /// The pages to fetch: one per keyword with `{kw}`, else the URL once.
    fn pages(&self, keywords: &[String]) -> Vec<String> {
        if self.portal.url.contains(KW) {
            keywords
                .iter()
                .filter(|k| !k.trim().is_empty())
                .map(|k| portal_url(&self.portal.url, k.trim()))
                .collect()
        } else {
            vec![self.portal.url.clone()]
        }
    }

    /// Collect: robots check, fetch, parse each page.
    async fn run(&self, ctx: &CollectCtx<'_>) -> Collected {
        let own = CollectCtx {
            client: &self.client,
            ..*ctx
        };
        let mut status = SourceStatus::new(&self.key);
        let mut jobs = JobSet::new();
        for page in self.pages(ctx.keywords) {
            match self.robots.allowed(&page).await {
                Ok(true) => {}
                Ok(false) => {
                    status.state = SourceState::Robots;
                    status.error("blocked by the site's robots.txt");
                    break;
                }
                Err(PoliteError::Cooldown { until, .. } | PoliteError::Paused { until, .. }) => {
                    status.state = SourceState::PausedUntil { until };
                    break;
                }
                Err(e) => {
                    status.error(&e.to_string());
                    continue;
                }
            }
            let body = match fetch_page(&own, &mut status, &page).await {
                Ok(b) => b,
                Err(FetchStop::Paused(_)) => break,
                Err(FetchStop::Failed) => continue,
            };
            match parse_portal_page(&body, &page, self.portal.pattern.as_deref(), &self.key) {
                Ok(p) => {
                    (ctx.log)(format!("★ {}: {}", self.portal.name, p.jobs.len()));
                    for j in p.jobs {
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

impl Source for PortalSource {
    fn key(&self) -> &str {
        &self.key
    }

    fn region(&self) -> Region {
        self.portal.region
    }

    fn collect<'a>(&'a self, ctx: &'a CollectCtx<'a>) -> BoxFuture<'a, Collected> {
        Box::pin(self.run(ctx))
    }
}

/// Sources for the enabled portals, sharing one portal client and one
/// robots.txt checker (the scan uses the same pair for detail pages).
pub fn portal_sources(
    portals: &[CustomSource],
    client: &Arc<PoliteClient>,
    robots: &Arc<RobotsChecker>,
) -> Vec<Box<dyn Source>> {
    portals
        .iter()
        .filter(|p| p.enabled)
        .map(|p| Box::new(PortalSource::new(p.clone(), Arc::clone(client), Arc::clone(robots))) as Box<dyn Source>)
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use chrono::{TimeZone, Utc};
    use jf_net::clock::FakeClock;
    use jf_net::fetch::{FetchError, FetchFuture, Fetcher, Response};
    use jf_net::limiter::{FixedJitter, Limiter, RateLimits};
    use jf_net::retry::RetryPolicy;
    use jf_net::ssrf::LookupFuture;
    use std::collections::{HashMap, HashSet};
    use std::net::IpAddr;
    use std::sync::Mutex;
    use std::time::Duration;

    /// The hand-written sample listing (spec §15).
    const SAMPLE: &str = include_str!("../../../fixtures/portal/sample.html");
    /// The hand-written RSS feed.
    const RSS: &str = include_str!("../../../fixtures/portal/sample.rss");
    /// The hand-written Atom feed.
    const ATOM: &str = include_str!("../../../fixtures/portal/sample.atom");
    /// Where the sample page lives.
    const PAGE: &str = "https://www.example-careers.test/search?q=manager";

    #[test]
    fn detects_job_links_on_sample_page() {
        let (pattern, jobs) = detect_job_links(SAMPLE, PAGE, None, "custom_ex");
        assert_eq!(pattern.as_deref(), Some("/jobs/"));
        let titles: Vec<&str> = jobs.iter().map(|j| j.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "IT Project Manager",
                "Service Desk Team Lead",
                "Head of Operations",
                "Product Owner (Payments)"
            ]
        );
        assert_eq!(jobs[0].details, "Acme UAB · Vilnius · €4 000–5 500");
        assert_eq!(
            jobs[2].url,
            "https://www.example-careers.test/jobs/1046-head-of-operations"
        );
        assert!(
            jobs.iter()
                .all(|j| j.id.starts_with("custom_ex:") && !j.url.contains("other-site"))
        );
    }

    #[test]
    fn given_pattern_and_no_group() {
        let (pattern, jobs) = detect_job_links(SAMPLE, PAGE, Some(" /blog/ "), "c");
        assert_eq!(pattern.as_deref(), Some("/blog/"));
        assert_eq!(jobs.len(), 2);
        let few = r#"<a href="/jobs/1-a-b-c">Project manager one</a><a href="/jobs/2">Project manager two</a>"#;
        assert_eq!(detect_job_links(few, PAGE, None, "c"), (None, Vec::new()));
        assert_eq!(detect_job_links(SAMPLE, "not a url", None, "c"), (None, Vec::new()));
    }

    #[test]
    fn helpers() {
        assert!(is_nav_text("Sign in"));
        assert!(is_nav_text("Pradžia"));
        assert!(is_nav_text("Privacy policy"));
        assert!(!is_nav_text("About us and our mission"));
        assert!(!is_nav_text("IT Project Manager"));
        assert!(is_deep("/jobs/1044"));
        assert!(is_deep("/jobs/it-project-manager"));
        assert!(!is_deep("/jobs/it-manager"));
        assert_eq!(
            portal_url("https://x.lt/s?q={kw}", "projektų vadovas"),
            "https://x.lt/s?q=projekt%C5%B3+vadovas"
        );
        assert_eq!(portal_key("abc"), "custom_abc");
        assert_eq!(test_keyword(&[" ".into(), "pm".into()]), "pm");
        assert_eq!(test_keyword(&[]), "manager");
    }

    #[test]
    fn feeds() {
        assert!(is_feed(RSS));
        assert!(is_feed(ATOM));
        assert!(is_feed("\u{feff}<rss version=\"2.0\"></rss>"));
        assert!(!is_feed(SAMPLE));
        assert!(!is_feed("<?xml version=\"1.0\"?><html></html>"));
        let jobs = parse_feed(RSS, "c").unwrap();
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].title, "IT Project Manager");
        assert_eq!(jobs[0].url, "https://example-careers.test/jobs/1044-it-project-manager");
        assert_eq!(jobs[0].description.as_deref(), Some("Lead IT projects in Vilnius."));
        assert_eq!(jobs[1].description.as_deref(), Some("Run a team of 8 agents."));
        let atom = parse_portal_page(ATOM, "https://example-careers.test/feed", None, "c").unwrap();
        assert_eq!(atom.kind, PageKind::Rss);
        assert_eq!(atom.jobs[0].title, "Remote Delivery Manager");
        assert_eq!(atom.jobs[0].description.as_deref(), Some("Remote, EU time zones."));
        assert!(parse_feed("<rss><channel><item>", "c").is_err() || parse_feed("<rss>", "c").unwrap().is_empty());
        let html = parse_portal_page(SAMPLE, PAGE, None, "c").unwrap();
        assert_eq!((html.kind, html.jobs.len()), (PageKind::Html, 4));
    }

    /// A portal entry.
    fn portal(id: &str, url: &str) -> CustomSource {
        CustomSource {
            id: id.into(),
            name: id.into(),
            url: url.into(),
            pattern: None,
            region: Region::Lt,
            enabled: true,
        }
    }

    #[test]
    fn adding_portals() {
        let draft = PortalDraft {
            name: " ".into(),
            url: " https://www.example-careers.test/search?q={kw} ".into(),
            pattern: "".into(),
            region: Region::Eu,
        };
        let tested = Some("https://www.example-careers.test/search?q={kw}");
        assert_eq!(add_portal(&[], &draft, None), Err(PortalError::NotTested));
        assert_eq!(
            add_portal(&[], &draft, Some("https://other.test/")),
            Err(PortalError::NotTested)
        );
        let p = add_portal(&[portal("examplecaree", "https://a.test/")], &draft, tested).unwrap();
        assert_eq!(p.id, "examplecare2");
        assert_eq!(p.name, "example-careers.test");
        assert_eq!((p.pattern, p.region, p.enabled), (None, Region::Eu, true));
        let full: Vec<CustomSource> = (0..30)
            .map(|i| portal(&format!("p{i}"), &format!("https://p{i}.test/")))
            .collect();
        assert_eq!(add_portal(&full, &draft, tested), Err(PortalError::TooMany));
        let dup = [portal("x", "https://www.example-careers.test/search?q={kw}")];
        assert_eq!(add_portal(&dup, &draft, tested), Err(PortalError::Exists));
        let long = PortalDraft {
            pattern: "x".repeat(81),
            ..draft.clone()
        };
        assert_eq!(add_portal(&[], &long, tested).unwrap_err().code(), "PATTERN_TOO_LONG");
        let bad = PortalDraft {
            url: "ftp://x.test/".into(),
            ..draft.clone()
        };
        assert_eq!(
            add_portal(&[], &bad, Some("ftp://x.test/")).unwrap_err().code(),
            "BAD_URL"
        );
        let named = PortalDraft {
            name: "N".repeat(50),
            ..draft
        };
        assert_eq!(add_portal(&[], &named, tested).unwrap().name.len(), 40);
        assert_eq!(new_portal_id("www.cv.lt", &[]), "cv");
        assert_eq!(new_portal_id("123.45.67.89", &[]), "1234567");
        assert_eq!(new_portal_id("---.test", &[]), "portal");
    }

    /// Serves pages by URL; unknown URLs → 404.
    struct Pages(HashMap<String, (u16, String)>, Mutex<Vec<String>>);

    impl Fetcher for Pages {
        fn get<'a>(&'a self, url: &'a str, _t: Duration) -> FetchFuture<'a> {
            self.1.lock().unwrap().push(url.to_string());
            let r = self.0.get(url).map_or_else(
                || {
                    Ok(Response {
                        status: 404,
                        ..Default::default()
                    })
                },
                |(s, b)| {
                    Ok(Response {
                        status: *s,
                        body: b.clone(),
                        ..Default::default()
                    })
                },
            );
            let _: &Result<Response, FetchError> = &r;
            Box::pin(async move { r })
        }
    }

    /// Every host resolves to one public address.
    struct Public;

    impl HostResolver for Public {
        fn lookup(&self, _host: &str) -> LookupFuture {
            Box::pin(async { Ok(vec!["93.184.216.34".parse::<IpAddr>().unwrap()]) })
        }
    }

    /// A polite client over fixed pages, and the fetcher.
    fn client(pages: &[(&str, u16, &str)]) -> (Arc<PoliteClient>, Arc<Pages>) {
        let clock = FakeClock::new(Utc.with_ymd_and_hms(2026, 12, 8, 9, 0, 0).unwrap());
        let f = Arc::new(Pages(
            pages
                .iter()
                .map(|(u, s, b)| ((*u).to_string(), (*s, (*b).to_string())))
                .collect(),
            Mutex::new(Vec::new()),
        ));
        let lim = Arc::new(Limiter::new(
            RateLimits::default(),
            Arc::new(clock.clone()),
            Arc::new(FixedJitter(0.0)),
        ));
        (
            Arc::new(PoliteClient::new(
                f.clone(),
                lim,
                Arc::new(clock),
                RetryPolicy::default(),
            )),
            f,
        )
    }

    #[tokio::test(start_paused = true)]
    async fn portal_test_outcomes() {
        let tpl = "https://www.example-careers.test/search?q={kw}";
        let (c, _) = client(&[(PAGE, 200, SAMPLE)]);
        let robots = RobotsChecker::new(Arc::clone(&c));
        let r = test_portal(&c, &robots, &Public, tpl, None, "manager").await.unwrap();
        assert_eq!(
            (r.found, r.kind, r.pattern.as_deref()),
            (4, PageKind::Html, Some("/jobs/"))
        );
        assert_eq!(r.samples[0].title, "IT Project Manager");
        assert_eq!(r.url, tpl);

        let (c, _) = client(&[
            (
                "https://www.example-careers.test/robots.txt",
                200,
                "User-agent: *\nDisallow: /search",
            ),
            (PAGE, 200, SAMPLE),
        ]);
        let robots = RobotsChecker::new(Arc::clone(&c));
        let e = test_portal(&c, &robots, &Public, tpl, None, "manager")
            .await
            .unwrap_err();
        assert_eq!(e.code(), "ROBOTS_BLOCKED");

        let (c, _) = client(&[(PAGE, 200, "<html><a href='/x'>Short</a></html>")]);
        let robots = RobotsChecker::new(Arc::clone(&c));
        let e = test_portal(&c, &robots, &Public, tpl, None, "manager")
            .await
            .unwrap_err();
        assert_eq!(e.code(), "NO_JOBS_FOUND");

        let (c, _) = client(&[]);
        let robots = RobotsChecker::new(Arc::clone(&c));
        let e = test_portal(&c, &robots, &Public, tpl, None, "manager")
            .await
            .unwrap_err();
        assert_eq!(e, PortalError::LoadError("HTTP 404".into()));
        let e = test_portal(&c, &robots, &Public, "http://localhost/{kw}", None, "pm")
            .await
            .unwrap_err();
        assert_eq!(e.code(), "BAD_URL");
    }

    #[tokio::test(start_paused = true)]
    async fn portal_source_collects_and_respects_robots() {
        let (c, f) = client(&[
            ("https://www.example-careers.test/search?q=pm", 200, SAMPLE),
            ("https://www.example-careers.test/search?q=cto", 200, RSS),
            ("https://blocked.test/robots.txt", 200, "User-agent: *\nDisallow: /"),
        ]);
        let mut a = portal("ex", "https://www.example-careers.test/search?q={kw}");
        a.region = Region::Eu;
        let b = portal("bl", "https://blocked.test/jobs");
        let mut off = portal("off", "https://off.test/");
        off.enabled = false;
        let robots = Arc::new(RobotsChecker::new(Arc::clone(&c)));
        let sources = portal_sources(&[a, b, off], &c, &robots);
        assert_eq!(sources.len(), 2);
        assert_eq!((sources[0].key(), sources[0].region()), ("custom_ex", Region::Eu));
        let keywords: Vec<String> = vec!["pm".into(), "cto".into()];
        let known = HashSet::new();
        let log = |_l: String| {};
        let (other, _) = client(&[]);
        let ctx = CollectCtx {
            client: &other,
            keywords: &keywords,
            pages_per_keyword: 2,
            stop_when_only_known: false,
            known: &known,
            log: &log,
        };
        let out = sources[0].collect(&ctx).await;
        assert_eq!(out.status.state, SourceState::Ok);
        // 4 HTML jobs + 2 feed items; the Service Desk link is the same URL in both → 5.
        assert_eq!(out.jobs.len(), 5);
        assert_eq!(out.status.requests, 2);
        let out = sources[1].collect(&ctx).await;
        assert_eq!(out.status.state, SourceState::Robots);
        assert_eq!(out.status.requests, 0);
        let calls = f.1.lock().unwrap().clone();
        assert!(!calls.iter().any(|u| u == "https://blocked.test/jobs"));
    }
}
