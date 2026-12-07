//! `robots.txt` for custom portals (spec §3.2, §4; plan task 3.7).
//!
//! Only the rules for user-agent `*` apply (we send a browser User-Agent, so
//! no named group is ours). Matching follows RFC 9309: rules match from the
//! start of the path (+ query); `*` matches any run of characters and a
//! trailing `$` anchors the end; the longest matching rule wins and `Allow`
//! wins a tie. An empty `Disallow:` allows everything.
//!
//! Fetching: a missing `robots.txt` (any 4xx) means no restriction; a server
//! error (5xx) means "assume disallowed" (RFC 9309 §2.3.1.4). The file is
//! fetched through the [`PoliteClient`] (so it obeys the per-host pause) with
//! the 15 s timeout, once per origin per scan.

use crate::fetch::ROBOTS_TIMEOUT;
use crate::retry::{PoliteClient, PoliteError};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

/// One `Allow` / `Disallow` rule.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Rule {
    /// `true` for `Allow`.
    allow: bool,
    /// The path pattern.
    pattern: String,
}

/// The `*` rules of one `robots.txt`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Robots {
    /// Rules from every `*` group, in file order.
    rules: Vec<Rule>,
}

impl Robots {
    /// No restrictions (missing file).
    pub fn allow_all() -> Self {
        Self::default()
    }

    /// Everything disallowed (server error).
    pub fn disallow_all() -> Self {
        Self {
            rules: vec![Rule {
                allow: false,
                pattern: "/".into(),
            }],
        }
    }

    /// Parse a `robots.txt`, keeping only the groups for `*`.
    pub fn parse(text: &str) -> Self {
        let mut rules = Vec::new();
        // Agents of the group being read, and whether a rule line closed the
        // agent list (the next user-agent line then starts a new group).
        let mut star = false;
        let mut in_rules = false;
        for raw in text.lines() {
            let line = raw.split('#').next().unwrap_or("").trim();
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim();
            match key.as_str() {
                "user-agent" => {
                    if in_rules {
                        star = false;
                        in_rules = false;
                    }
                    star |= value == "*";
                }
                "allow" | "disallow" => {
                    in_rules = true;
                    if star && !value.is_empty() {
                        rules.push(Rule {
                            allow: key == "allow",
                            pattern: value.to_string(),
                        });
                    }
                }
                _ => {}
            }
        }
        Self { rules }
    }

    /// Whether `path` (path plus optional `?query`) may be fetched.
    pub fn is_allowed(&self, path: &str) -> bool {
        let path = if path.is_empty() { "/" } else { path };
        let mut best: Option<(usize, bool)> = None;
        for r in &self.rules {
            if !pattern_matches(&r.pattern, path) {
                continue;
            }
            let len = r.pattern.len();
            best = match best {
                Some((l, a)) if l > len || (l == len && a) => Some((l, a)),
                _ => Some((len, r.allow)),
            };
        }
        best.is_none_or(|(_, allow)| allow)
    }

    /// Whether a full URL may be fetched (`false` if it does not parse).
    pub fn url_allowed(&self, url: &str) -> bool {
        reqwest::Url::parse(url).is_ok_and(|u| self.is_allowed(&path_and_query(&u)))
    }
}

/// The path plus `?query` of a URL.
fn path_and_query(u: &reqwest::Url) -> String {
    match u.query() {
        Some(q) => format!("{}?{q}", u.path()),
        None => u.path().to_string(),
    }
}

/// Whether a robots pattern matches the start of `path` (`*` = any run,
/// trailing `$` = end of path).
fn pattern_matches(pattern: &str, path: &str) -> bool {
    let (pat, anchored) = match pattern.strip_suffix('$') {
        Some(p) => (p, true),
        None => (pattern, false),
    };
    let p = pat.as_bytes();
    let s = path.as_bytes();
    // reach[j]: the pattern prefix read so far can match s[..j].
    let mut reach = vec![false; s.len() + 1];
    reach[0] = true;
    for &c in p {
        if c == b'*' {
            for j in 1..=s.len() {
                reach[j] |= reach[j - 1];
            }
        } else {
            for j in (1..=s.len()).rev() {
                reach[j] = reach[j - 1] && s[j - 1] == c;
            }
            reach[0] = false;
        }
    }
    if anchored {
        reach[s.len()]
    } else {
        reach.iter().any(|&r| r)
    }
}

/// The `robots.txt` URL for a page URL's origin.
pub fn robots_url(url: &str) -> Option<String> {
    let u = reqwest::Url::parse(url).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    let host = u.host_str()?;
    let port = u.port().map(|p| format!(":{p}")).unwrap_or_default();
    Some(format!("{}://{host}{port}/robots.txt", u.scheme()))
}

/// Interpret a `robots.txt` response status and body.
pub fn robots_from_response(status: u16, body: &str) -> Robots {
    match status {
        200..=299 => Robots::parse(body),
        500..=599 => Robots::disallow_all(),
        // 4xx (missing), 3xx left after redirects, anything else.
        _ => Robots::allow_all(),
    }
}

/// Checks URLs against their site's `robots.txt`, fetching each once per
/// scan.
#[derive(Debug)]
pub struct RobotsChecker {
    /// Polite client used to fetch the files.
    client: Arc<PoliteClient>,
    /// Parsed files by `robots.txt` URL.
    cache: Mutex<HashMap<String, Arc<Robots>>>,
}

impl RobotsChecker {
    /// A checker fetching through `client`.
    pub fn new(client: Arc<PoliteClient>) -> Self {
        Self {
            client,
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// Whether `url` may be fetched. Errors when the URL is not http(s) or
    /// the file could not be loaded (network error, host paused).
    pub async fn allowed(&self, url: &str) -> Result<bool, PoliteError> {
        let robots_url =
            robots_url(url).ok_or_else(|| PoliteError::Fetch(crate::fetch::FetchError::BadUrl(url.to_string())))?;
        let cached = self
            .cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&robots_url)
            .cloned();
        let robots = match cached {
            Some(r) => r,
            None => {
                let resp = self.client.get_with_timeout(&robots_url, ROBOTS_TIMEOUT).await?;
                let r = Arc::new(robots_from_response(resp.status, &resp.body));
                self.cache
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(robots_url, Arc::clone(&r));
                r
            }
        };
        Ok(robots.url_allowed(url))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::clock::FakeClock;
    use crate::fetch::{FetchError, FetchFuture, Fetcher, Response};
    use crate::limiter::{FixedJitter, Limiter, RateLimits};
    use crate::retry::RetryPolicy;
    use chrono::TimeZone;
    use std::time::Duration;

    const SAMPLE: &str = "\
# comment
User-agent: Googlebot
Disallow: /

User-agent: *
Disallow: /private/
Allow: /private/jobs/   # jobs are fine
Disallow: /*.pdf$
Disallow: /search?

User-agent: other
User-agent: *
Disallow: /tmp
Crawl-delay: 10
";

    #[test]
    fn star_rules_only() {
        let r = Robots::parse(SAMPLE);
        assert!(r.is_allowed("/"));
        assert!(r.is_allowed("/jobs"));
        assert!(!r.is_allowed("/private/x"));
        assert!(r.is_allowed("/private/jobs/1"), "longer allow wins");
        assert!(!r.is_allowed("/files/cv.pdf"));
        assert!(r.is_allowed("/files/cv.pdf?x=1"), "$ anchors the end");
        assert!(!r.is_allowed("/search?q=pm"));
        assert!(r.is_allowed("/search"));
        assert!(!r.is_allowed("/tmp/a"), "second * group merged");
    }

    #[test]
    fn group_without_star_ignored() {
        let r = Robots::parse("User-agent: bot\nDisallow: /\n\nUser-agent: *\nDisallow:\n");
        assert!(r.is_allowed("/anything"));
        let r = Robots::parse("User-agent: bot\nDisallow: /\n");
        assert!(r.is_allowed("/anything"));
    }

    #[test]
    fn tie_goes_to_allow() {
        let r = Robots::parse("User-agent: *\nDisallow: /page\nAllow: /page\n");
        assert!(r.is_allowed("/page"));
        let r = Robots::parse("user-agent: *\nDISALLOW: /\n");
        assert!(!r.is_allowed("/"));
        assert!(!r.is_allowed(""), "empty path is /");
    }

    #[test]
    fn patterns() {
        assert!(pattern_matches("/a*c", "/abbbc/x"));
        assert!(pattern_matches("/a*c$", "/abc"));
        assert!(!pattern_matches("/a*c$", "/abcd"));
        assert!(pattern_matches("*", "/x"));
        assert!(pattern_matches("/", "/x"));
        assert!(!pattern_matches("/b", "/a"));
        assert!(pattern_matches("/a$", "/a"));
        assert!(!pattern_matches("/a$", "/ab"));
        assert!(pattern_matches("/**x", "/x"));
    }

    #[test]
    fn urls() {
        assert_eq!(
            robots_url("https://jobs.example.com/a/b?c=1").as_deref(),
            Some("https://jobs.example.com/robots.txt")
        );
        assert_eq!(
            robots_url("http://x.lt:8080/p").as_deref(),
            Some("http://x.lt:8080/robots.txt")
        );
        assert_eq!(robots_url("ftp://x.lt/p"), None);
        assert_eq!(robots_url("nope"), None);
        let r = Robots::parse(SAMPLE);
        assert!(!r.url_allowed("https://x.lt/search?q=1"));
        assert!(r.url_allowed("https://x.lt/jobs"));
        assert!(!r.url_allowed("not a url"));
    }

    #[test]
    fn statuses() {
        assert!(robots_from_response(404, "").is_allowed("/x"));
        assert!(robots_from_response(403, "").is_allowed("/x"));
        assert!(!robots_from_response(500, "").is_allowed("/x"));
        assert!(!robots_from_response(200, "User-agent: *\nDisallow: /x").is_allowed("/x"));
    }

    /// A fetcher answering by URL and counting requests.
    struct Pages {
        /// URL → (status, body).
        pages: HashMap<String, (u16, String)>,
        /// Requested URLs.
        calls: Mutex<Vec<String>>,
    }

    impl Fetcher for Pages {
        fn get<'a>(&'a self, url: &'a str, timeout: Duration) -> FetchFuture<'a> {
            assert_eq!(timeout, ROBOTS_TIMEOUT);
            self.calls.lock().unwrap().push(url.to_string());
            let r = self.pages.get(url).map_or_else(
                || Err(FetchError::Network("refused".into())),
                |(status, body)| {
                    Ok(Response {
                        status: *status,
                        body: body.clone(),
                        ..Default::default()
                    })
                },
            );
            Box::pin(async move { r })
        }
    }

    /// A checker over fixed pages.
    fn checker(pages: &[(&str, u16, &str)]) -> (RobotsChecker, Arc<Pages>) {
        let clock = FakeClock::new(chrono::Utc.with_ymd_and_hms(2026, 12, 7, 9, 0, 0).unwrap());
        let fetcher = Arc::new(Pages {
            pages: pages
                .iter()
                .map(|(u, s, b)| ((*u).to_string(), (*s, (*b).to_string())))
                .collect(),
            calls: Mutex::new(Vec::new()),
        });
        let limiter = Arc::new(Limiter::new(
            RateLimits::default(),
            Arc::new(clock.clone()),
            Arc::new(FixedJitter(0.0)),
        ));
        let client = PoliteClient::new(fetcher.clone(), limiter, Arc::new(clock), RetryPolicy::default());
        (RobotsChecker::new(Arc::new(client)), fetcher)
    }

    /// Fetched once per origin, then cached; missing file allows all; a
    /// network error is an error.
    #[tokio::test(start_paused = true)]
    async fn checker_fetches_once_and_caches() {
        let (c, f) = checker(&[
            ("https://a.lt/robots.txt", 200, "User-agent: *\nDisallow: /admin"),
            ("https://b.lt/robots.txt", 404, "not found"),
        ]);
        assert!(c.allowed("https://a.lt/jobs").await.unwrap());
        assert!(!c.allowed("https://a.lt/admin/x").await.unwrap());
        assert!(
            c.allowed("https://www.b.lt/x").await.is_err(),
            "different origin, not served"
        );
        assert!(c.allowed("https://b.lt/anything").await.unwrap());
        assert_eq!(c.allowed("mailto:x@y.lt").await.unwrap_err().code(), "BAD_URL");
        assert_eq!(
            *f.calls.lock().unwrap(),
            [
                "https://a.lt/robots.txt",
                "https://www.b.lt/robots.txt",
                "https://b.lt/robots.txt"
            ]
        );
    }
}
