//! The `Source` trait and what every source shares (spec §3, §5; plan task
//! 4.1): the collect context, per-source status, request error handling
//! and the keyword × page loop.

use crate::job::{Job, JobSet};
use chrono::{DateTime, Utc};
use jf_core::config::Region;
use jf_net::retry::{PoliteClient, PoliteError};
use serde::Serialize;
use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;

/// Longest stored error message, in characters (plan 4.1).
pub const MAX_ERROR: usize = 120;

/// What a source needs for one scan.
pub struct CollectCtx<'a> {
    /// The polite client (limiter, back-off, cooldowns).
    pub client: &'a PoliteClient,
    /// Search keywords (the CV queries).
    pub keywords: &'a [String],
    /// Listing pages per keyword (`pages_per_keyword`, default 2).
    pub pages_per_keyword: u32,
    /// Stop paging when a page holds only jobs already in the database
    /// (`stop_paging_when_no_new`).
    pub stop_when_only_known: bool,
    /// Ids of jobs already in the database.
    pub known: &'a HashSet<String>,
    /// Live log line sink (e.g. `cvbankas «manager» page 1: 12`).
    pub log: &'a (dyn Fn(String) + Send + Sync),
}

impl std::fmt::Debug for CollectCtx<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CollectCtx")
            .field("keywords", &self.keywords)
            .field("pages_per_keyword", &self.pages_per_keyword)
            .finish_non_exhaustive()
    }
}

/// How a source's run ended (spec §5 "per-source status").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceState {
    /// Finished (possibly with some failed requests).
    Ok,
    /// The site asked to slow down; skipped until then.
    PausedUntil {
        /// End of the cooldown.
        until: DateTime<Utc>,
    },
    /// The site's robots.txt forbids the page (custom portals).
    Robots,
    /// Nothing could be collected.
    Error,
}

/// Per-source status saved with the run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct SourceStatus {
    /// Source key.
    pub source: String,
    /// Jobs found (after de-duplication).
    pub found: usize,
    /// Requests made.
    pub requests: usize,
    /// Outcome.
    pub state: SourceState,
    /// Detail pages left for the next scan (filled by the pipeline).
    pub queued: usize,
    /// Last error message, ≤ [`MAX_ERROR`] characters.
    pub last_error: Option<String>,
}

impl SourceStatus {
    /// A fresh status.
    pub fn new(source: &str) -> Self {
        Self {
            source: source.to_string(),
            found: 0,
            requests: 0,
            state: SourceState::Ok,
            queued: 0,
            last_error: None,
        }
    }

    /// Record an error message (cut to [`MAX_ERROR`]).
    pub fn error(&mut self, msg: &str) {
        self.last_error = Some(crate::job::clean(msg, MAX_ERROR));
    }
}

/// A source's result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collected {
    /// The jobs, de-duplicated, in first-seen order.
    pub jobs: Vec<Job>,
    /// Status for the run's sources list.
    pub status: SourceStatus,
}

/// A boxed, sendable future borrowing for `'a`.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A job source.
pub trait Source: Send + Sync {
    /// The source key (`cvbankas`, `remoteok`, …).
    fn key(&self) -> &str;
    /// The region it serves.
    fn region(&self) -> Region;
    /// Collect listings. Never fails: problems end up in the status.
    fn collect<'a>(&'a self, ctx: &'a CollectCtx<'a>) -> BoxFuture<'a, Collected>;
}

/// Why a page fetch stopped the work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchStop {
    /// The host is cooling down: stop the whole source.
    Paused(DateTime<Utc>),
    /// This request failed: go on with the next keyword.
    Failed,
}

/// GET a page for a source: counts the request, turns errors and non-2xx
/// statuses into the status, and returns the body on success.
pub async fn fetch_page(ctx: &CollectCtx<'_>, status: &mut SourceStatus, url: &str) -> Result<String, FetchStop> {
    status.requests += 1;
    match ctx.client.get(url).await {
        Ok(resp) if resp.is_success() => Ok(resp.body),
        Ok(resp) => {
            status.error(&format!("HTTP {} for {url}", resp.status));
            Err(FetchStop::Failed)
        }
        Err(PoliteError::Cooldown { until, .. } | PoliteError::Paused { until, .. }) => {
            status.state = SourceState::PausedUntil { until };
            Err(FetchStop::Paused(until))
        }
        Err(e) => {
            status.error(&e.to_string());
            Err(FetchStop::Failed)
        }
    }
}

/// Final state: `Error` when nothing was found and a request failed.
pub fn finish(status: &mut SourceStatus, jobs: &JobSet) {
    status.found = jobs.len();
    if status.state == SourceState::Ok && jobs.is_empty() && status.last_error.is_some() {
        status.state = SourceState::Error;
    }
}

/// Whether to stop paging after a page (spec §4 "Paging").
pub fn stop_paging(page: &[Job], added: usize, ctx: &CollectCtx<'_>) -> bool {
    page.is_empty() || added == 0 || (ctx.stop_when_only_known && page.iter().all(|j| ctx.known.contains(&j.id)))
}

/// The keyword × page loop for paged HTML sources: `url(kw, page)` builds a
/// listing URL (`page` from 0), `parse(body)` parses it.
pub async fn collect_paged(
    key: &str,
    ctx: &CollectCtx<'_>,
    url: impl Fn(&str, u32) -> String,
    parse: impl Fn(&str) -> Vec<Job>,
) -> Collected {
    let mut status = SourceStatus::new(key);
    let mut jobs = JobSet::new();
    'keywords: for kw in ctx.keywords {
        for page in 0..ctx.pages_per_keyword.max(1) {
            let body = match fetch_page(ctx, &mut status, &url(kw, page)).await {
                Ok(b) => b,
                Err(FetchStop::Paused(_)) => break 'keywords,
                Err(FetchStop::Failed) => continue 'keywords,
            };
            let found = parse(&body);
            let added = found.iter().filter(|j| jobs.add((*j).clone())).count();
            (ctx.log)(format!("{key} «{kw}» page {}: {}", page + 1, found.len()));
            if stop_paging(&found, added, ctx) {
                break;
            }
        }
    }
    finish(&mut status, &jobs);
    Collected {
        jobs: jobs.into_vec(),
        status,
    }
}

/// One request per keyword (API sources without paging): `url(kw)` builds
/// the request, `parse(body)` parses it; a parse error is recorded and the
/// next keyword goes on.
pub async fn collect_per_keyword(
    key: &str,
    ctx: &CollectCtx<'_>,
    url: impl Fn(&str) -> String,
    parse: impl Fn(&str) -> Result<Vec<Job>, String>,
) -> Collected {
    let mut status = SourceStatus::new(key);
    let mut jobs = JobSet::new();
    for kw in ctx.keywords {
        let body = match fetch_page(ctx, &mut status, &url(kw)).await {
            Ok(b) => b,
            Err(FetchStop::Paused(_)) => break,
            Err(FetchStop::Failed) => continue,
        };
        match parse(&body) {
            Ok(found) => {
                (ctx.log)(format!("{key} «{kw}»: {}", found.len()));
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

/// Fetch one feed once (keyword-less sources) and parse it.
pub async fn collect_once(
    key: &str,
    ctx: &CollectCtx<'_>,
    url: &str,
    parse: impl Fn(&str) -> Result<Vec<Job>, String>,
) -> Collected {
    let mut status = SourceStatus::new(key);
    let mut jobs = JobSet::new();
    if let Ok(body) = fetch_page(ctx, &mut status, url).await {
        match parse(&body) {
            Ok(found) => {
                (ctx.log)(format!("{key}: {}", found.len()));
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use chrono::TimeZone;
    use jf_net::clock::FakeClock;
    use jf_net::fetch::{FetchError, FetchFuture, Fetcher, Response};
    use jf_net::limiter::{FixedJitter, Limiter, RateLimits};
    use jf_net::retry::RetryPolicy;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    /// Serves pages by URL; unknown URLs fail; records requests.
    struct Pages {
        /// URL → (status, body).
        pages: HashMap<String, (u16, String)>,
        /// Requested URLs in order.
        calls: Mutex<Vec<String>>,
    }

    impl Fetcher for Pages {
        fn get<'a>(&'a self, url: &'a str, _t: Duration) -> FetchFuture<'a> {
            self.calls.lock().unwrap().push(url.to_string());
            let r = self.pages.get(url).map_or_else(
                || Err(FetchError::Network("refused".into())),
                |(s, b)| {
                    Ok(Response {
                        status: *s,
                        body: b.clone(),
                        ..Default::default()
                    })
                },
            );
            Box::pin(async move { r })
        }
    }

    /// A polite client over fixed pages, plus the fetcher for inspection.
    fn client(pages: &[(&str, u16, &str)]) -> (PoliteClient, Arc<Pages>) {
        let clock = FakeClock::new(Utc.with_ymd_and_hms(2026, 12, 8, 9, 0, 0).unwrap());
        let f = Arc::new(Pages {
            pages: pages
                .iter()
                .map(|(u, s, b)| ((*u).to_string(), (*s, (*b).to_string())))
                .collect(),
            calls: Mutex::new(Vec::new()),
        });
        let lim = Arc::new(Limiter::new(
            RateLimits::default(),
            Arc::new(clock.clone()),
            Arc::new(FixedJitter(0.0)),
        ));
        (
            PoliteClient::new(f.clone(), lim, Arc::new(clock), RetryPolicy::default()),
            f,
        )
    }

    /// `p:<ids>` pages: one job per comma-separated id.
    fn parse(body: &str) -> Vec<Job> {
        body.split(',')
            .filter(|s| !s.is_empty())
            .map(|id| Job::new("t", id, &format!("https://t.lt/{id}"), id))
            .collect()
    }

    /// Page URL for the test source.
    fn url(kw: &str, page: u32) -> String {
        format!("https://t.lt/?q={kw}&p={page}")
    }

    /// Run the paged loop over `pages` with keywords and known ids.
    async fn run(
        pages: &[(&str, u16, &str)],
        kws: &[&str],
        known: &[&str],
        only_known: bool,
    ) -> (Collected, Vec<String>, Vec<String>) {
        let (c, f) = client(pages);
        let keywords: Vec<String> = kws.iter().map(|s| (*s).to_string()).collect();
        let known: HashSet<String> = known.iter().map(|s| format!("t:{s}")).collect();
        let lines = Arc::new(Mutex::new(Vec::new()));
        let sink = lines.clone();
        let log = move |l: String| sink.lock().unwrap().push(l);
        let ctx = CollectCtx {
            client: &c,
            keywords: &keywords,
            pages_per_keyword: 3,
            stop_when_only_known: only_known,
            known: &known,
            log: &log,
        };
        let out = collect_paged("t", &ctx, url, parse).await;
        let calls = f.calls.lock().unwrap().clone();
        let lines = lines.lock().unwrap().clone();
        (out, calls, lines)
    }

    #[tokio::test(start_paused = true)]
    async fn pages_until_empty_and_dedupes_across_keywords() {
        let (out, calls, lines) = run(
            &[
                ("https://t.lt/?q=a&p=0", 200, "1,2"),
                ("https://t.lt/?q=a&p=1", 200, "3"),
                ("https://t.lt/?q=a&p=2", 200, ""),
                ("https://t.lt/?q=b&p=0", 200, "2,4"),
                ("https://t.lt/?q=b&p=1", 200, "2,4"),
            ],
            &["a", "b"],
            &[],
            false,
        )
        .await;
        assert_eq!(
            out.jobs.iter().map(|j| j.id.as_str()).collect::<Vec<_>>(),
            ["t:1", "t:2", "t:3", "t:4"]
        );
        // b page 2 adds nothing new → stop.
        assert_eq!(calls.len(), 5);
        assert_eq!(out.status.found, 4);
        assert_eq!(out.status.requests, 5);
        assert_eq!(out.status.state, SourceState::Ok);
        assert_eq!(lines[0], "t «a» page 1: 2");
    }

    #[tokio::test(start_paused = true)]
    async fn stops_on_only_known_when_enabled() {
        let pages = [
            ("https://t.lt/?q=a&p=0", 200, "1,2"),
            ("https://t.lt/?q=a&p=1", 200, "3"),
        ];
        let (_, calls, _) = run(&pages, &["a"], &["1", "2"], true).await;
        assert_eq!(calls.len(), 1);
        let (_, calls, _) = run(&pages, &["a"], &["1", "2"], false).await;
        assert_eq!(calls.len(), 3, "setting off: keeps paging (third page fails)");
    }

    #[tokio::test(start_paused = true)]
    async fn errors_skip_keyword_and_set_state() {
        let (out, calls, _) = run(
            &[("https://t.lt/?q=a&p=0", 500, ""), ("https://t.lt/?q=b&p=0", 200, "")],
            &["a", "b"],
            &[],
            false,
        )
        .await;
        assert_eq!(calls.len(), 2, "keyword a skipped after its error");
        assert_eq!(out.status.state, SourceState::Error);
        assert_eq!(
            out.status.last_error.as_deref(),
            Some("HTTP 500 for https://t.lt/?q=a&p=0")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn cooldown_stops_the_source() {
        let (out, calls, _) = run(&[("https://t.lt/?q=a&p=0", 429, "")], &["a", "b"], &[], false).await;
        assert_eq!(calls.len(), 3, "429 + two retries, then no more requests");
        assert!(matches!(out.status.state, SourceState::PausedUntil { .. }));
        assert!(out.jobs.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn once_source_reports_parse_errors() {
        let (c, _) = client(&[("https://t.lt/feed", 200, "garbage")]);
        let known = HashSet::new();
        let log = |_l: String| {};
        let ctx = CollectCtx {
            client: &c,
            keywords: &[],
            pages_per_keyword: 2,
            stop_when_only_known: false,
            known: &known,
            log: &log,
        };
        let out = collect_once("t", &ctx, "https://t.lt/feed", |_| Err("invalid JSON".to_string())).await;
        assert_eq!(out.status.state, SourceState::Error);
        assert_eq!(out.status.requests, 1);
        let ok = collect_once("t", &ctx, "https://t.lt/feed", |b| {
            Ok(parse(&b.replace("garbage", "9")))
        })
        .await;
        assert_eq!(ok.status.found, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn per_keyword_source_goes_on_after_errors() {
        let (c, f) = client(&[
            ("https://t.lt/k?q=a", 200, "bad"),
            ("https://t.lt/k?q=b", 500, ""),
            ("https://t.lt/k?q=c", 200, "1,2"),
        ]);
        let known = HashSet::new();
        let log = |_l: String| {};
        let keywords: Vec<String> = ["a", "b", "c"].iter().map(|s| (*s).to_string()).collect();
        let ctx = CollectCtx {
            client: &c,
            keywords: &keywords,
            pages_per_keyword: 2,
            stop_when_only_known: false,
            known: &known,
            log: &log,
        };
        let out = collect_per_keyword(
            "t",
            &ctx,
            |kw| format!("https://t.lt/k?q={kw}"),
            |b| {
                if b == "bad" {
                    Err("invalid JSON".to_string())
                } else {
                    Ok(parse(b))
                }
            },
        )
        .await;
        assert_eq!(f.calls.lock().unwrap().len(), 3);
        assert_eq!(out.status.found, 2);
        assert_eq!(out.status.state, SourceState::Ok);
        assert!(out.status.last_error.is_some());
    }
}
