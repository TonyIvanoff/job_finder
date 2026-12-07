//! Polite requests with back-off (spec §4, plan task 3.4).
//!
//! [`PoliteClient::get`] makes a request through the per-host [`Limiter`] and
//! handles "slow down" answers (HTTP 429, 503, 999):
//! - wait for `Retry-After` (seconds or an HTTP date), else 30 s, then 90 s;
//! - at most `max_retries` retries (default 2);
//! - if the host still answers "slow down" after the last retry, or asks for
//!   more than 300 s, give up with [`PoliteError::Cooldown`]: the host is to be
//!   paused until now + max(Retry-After, cooldown hours). Saving the pause is
//!   the cooldown store's job (task 3.5).
//!
//! With a [`CooldownStore`] attached, a host that is cooling down is skipped
//! without a request ([`PoliteError::Paused`]), and a give-up is recorded in
//! the store and saved.
//!
//! The host slot stays held during a back-off, so no other request to that
//! host slips in. Transport errors are returned at once, without retrying.

use crate::clock::Clock;
use crate::cooldown::CooldownStore;
use crate::events::{NetEvent, NetLog, no_log};
use crate::fetch::{FetchError, Fetcher, PAGE_TIMEOUT, Response};
use crate::limiter::{Limiter, url_host_key};
use chrono::{DateTime, Utc};
use std::sync::Arc;
use std::time::Duration;

/// HTTP statuses that mean "slow down" (spec §4).
pub const THROTTLE_STATUSES: [u16; 3] = [429, 503, 999];

/// Waits before each retry when there is no `Retry-After` (spec §4); later
/// retries reuse the last value.
pub const DEFAULT_BACKOFF: [Duration; 2] = [Duration::from_secs(30), Duration::from_secs(90)];

/// A `Retry-After` longer than this sends the host straight to cooldown.
pub const MAX_RETRY_AFTER: Duration = Duration::from_secs(300);

/// Default retries after a "slow down" answer (spec §4).
pub const DEFAULT_MAX_RETRIES: u32 = 2;

/// Default cooldown when a host keeps throttling (spec §4: 6 h).
pub const DEFAULT_COOLDOWN: Duration = Duration::from_secs(6 * 3600);

/// Whether a status means "slow down".
pub fn is_throttle(status: u16) -> bool {
    THROTTLE_STATUSES.contains(&status)
}

/// Parse a `Retry-After` value: whole seconds, or an HTTP date (a date in
/// the past means zero). `None` if it is neither.
pub fn parse_retry_after(value: &str, now: DateTime<Utc>) -> Option<Duration> {
    let v = value.trim();
    if let Ok(secs) = v.parse::<u64>() {
        return Some(Duration::from_secs(secs));
    }
    let date = DateTime::parse_from_rfc2822(v).ok()?.with_timezone(&Utc);
    Some((date - now).to_std().unwrap_or(Duration::ZERO))
}

/// The wait before retry number `retry` (0-based) when there is no
/// `Retry-After`.
pub fn default_backoff(retry: u32) -> Duration {
    let i = usize::try_from(retry)
        .unwrap_or(usize::MAX)
        .min(DEFAULT_BACKOFF.len() - 1);
    DEFAULT_BACKOFF[i]
}

/// Retry settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Retries after a "slow down" answer.
    pub max_retries: u32,
    /// Shortest cooldown when a host keeps throttling.
    pub cooldown: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: DEFAULT_MAX_RETRIES,
            cooldown: DEFAULT_COOLDOWN,
        }
    }
}

impl RetryPolicy {
    /// The policy from config values; a negative or non-finite cooldown means
    /// zero (clamping to the defaults is task 3.6).
    pub fn from_config(max_retries: u32, cooldown_hours: f64) -> Self {
        let secs = cooldown_hours * 3600.0;
        let cooldown = if secs.is_finite() && secs > 0.0 {
            Duration::try_from_secs_f64(secs).unwrap_or(Duration::MAX)
        } else {
            Duration::ZERO
        };
        Self { max_retries, cooldown }
    }

    /// The cooldown end for a host that keeps throttling: now + max(Retry-After,
    /// cooldown).
    pub fn cooldown_until(&self, now: DateTime<Utc>, retry_after: Option<Duration>) -> DateTime<Utc> {
        let d = retry_after.unwrap_or(Duration::ZERO).max(self.cooldown);
        now + chrono::Duration::from_std(d).unwrap_or(chrono::Duration::MAX)
    }
}

/// Why a polite request gave up.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PoliteError {
    /// The request failed below HTTP.
    #[error(transparent)]
    Fetch(#[from] FetchError),
    /// The host keeps asking to slow down; pause it until `until`.
    #[error("{host}: HTTP {status}, paused until {until}")]
    Cooldown {
        /// Limiter key of the host.
        host: String,
        /// The last "slow down" status.
        status: u16,
        /// When the host may be asked again.
        until: DateTime<Utc>,
    },
    /// The host was already cooling down; no request was made.
    #[error("{host}: paused until {until}")]
    Paused {
        /// Limiter key of the host.
        host: String,
        /// When the host may be asked again.
        until: DateTime<Utc>,
    },
}

impl PoliteError {
    /// Stable error code for the UI and source status.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Fetch(e) => e.code(),
            Self::Cooldown { .. } => "COOLDOWN",
            Self::Paused { .. } => "PAUSED_UNTIL",
        }
    }
}

/// A fetcher wrapped with the per-host limiter and back-off. Share it across
/// the source tasks of a scan.
pub struct PoliteClient {
    /// The HTTP client.
    fetcher: Arc<dyn Fetcher>,
    /// Per-host pauses and one-at-a-time.
    limiter: Arc<Limiter>,
    /// Time for back-off waits and cooldown ends.
    clock: Arc<dyn Clock>,
    /// Retry settings.
    policy: RetryPolicy,
    /// Persisted cooldowns, if attached.
    cooldowns: Option<Arc<CooldownStore>>,
    /// Where back-off, cooldown and skip events go.
    log: NetLog,
}

impl std::fmt::Debug for PoliteClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PoliteClient")
            .field("policy", &self.policy)
            .finish_non_exhaustive()
    }
}

impl PoliteClient {
    /// A client from its parts.
    pub fn new(fetcher: Arc<dyn Fetcher>, limiter: Arc<Limiter>, clock: Arc<dyn Clock>, policy: RetryPolicy) -> Self {
        Self {
            fetcher,
            limiter,
            clock,
            policy,
            cooldowns: None,
            log: no_log(),
        }
    }

    /// Send back-off, cooldown and skip events to `log`.
    pub fn with_log(mut self, log: NetLog) -> Self {
        self.log = log;
        self
    }

    /// Attach a cooldown store: cooled hosts are skipped, give-ups recorded.
    pub fn with_cooldowns(mut self, store: Arc<CooldownStore>) -> Self {
        self.cooldowns = Some(store);
        self
    }

    /// The attached cooldown store.
    pub fn cooldowns(&self) -> Option<&Arc<CooldownStore>> {
        self.cooldowns.as_ref()
    }

    /// `Paused` if the host is cooling down now.
    fn check_paused(&self, host: &str) -> Result<(), PoliteError> {
        let until = self
            .cooldowns
            .as_ref()
            .and_then(|c| c.paused_until(host, self.clock.wall()));
        match until {
            Some(until) => {
                (self.log)(NetEvent::Skipped {
                    host: host.to_string(),
                    until,
                });
                Err(PoliteError::Paused {
                    host: host.to_string(),
                    until,
                })
            }
            None => Ok(()),
        }
    }

    /// GET a page or API with the page timeout.
    pub async fn get(&self, url: &str) -> Result<Response, PoliteError> {
        self.get_with_timeout(url, PAGE_TIMEOUT).await
    }

    /// GET with a given timeout (e.g. `ROBOTS_TIMEOUT`).
    pub async fn get_with_timeout(&self, url: &str, timeout: Duration) -> Result<Response, PoliteError> {
        let host = url_host_key(url).ok_or_else(|| FetchError::BadUrl(url.to_string()))?;
        self.check_paused(&host)?;
        let _permit = self.limiter.acquire(&host).await;
        // Another task may have cooled the host while we waited.
        self.check_paused(&host)?;
        let mut retry = 0u32;
        loop {
            let resp = self.fetcher.get(url, timeout).await?;
            if !is_throttle(resp.status) {
                return Ok(resp);
            }
            let now = self.clock.wall();
            let retry_after = resp.header("retry-after").and_then(|v| parse_retry_after(v, now));
            let too_long = retry_after.is_some_and(|d| d > MAX_RETRY_AFTER);
            if too_long || retry >= self.policy.max_retries {
                let until = self.policy.cooldown_until(now, retry_after);
                if let Some(store) = &self.cooldowns {
                    store.set(&host, until);
                    // Best effort: the scan saves the store again at its end.
                    let _ = store.save();
                }
                (self.log)(NetEvent::Cooldown {
                    host: host.clone(),
                    status: resp.status,
                    until,
                });
                return Err(PoliteError::Cooldown {
                    host,
                    status: resp.status,
                    until,
                });
            }
            let wait = retry_after.unwrap_or_else(|| default_backoff(retry));
            (self.log)(NetEvent::BackOff {
                host: host.clone(),
                status: resp.status,
                wait,
            });
            self.clock.sleep(wait).await;
            retry += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::clock::FakeClock;
    use crate::fetch::FetchFuture;
    use crate::limiter::{FixedJitter, RateLimits};
    use chrono::TimeZone;
    use std::collections::{BTreeMap, VecDeque};
    use std::sync::Mutex;

    /// Fixed wall start.
    fn start() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 7, 9, 0, 0).unwrap()
    }

    /// A fetcher that plays back scripted answers and records the virtual
    /// time of each request.
    struct Script {
        /// Answers in order; the last one repeats.
        answers: Mutex<VecDeque<Result<Response, FetchError>>>,
        /// Clock to timestamp requests.
        clock: FakeClock,
        /// Elapsed time at each request.
        calls: Mutex<Vec<Duration>>,
    }

    impl Fetcher for Script {
        fn get<'a>(&'a self, _url: &'a str, _timeout: Duration) -> FetchFuture<'a> {
            self.calls.lock().unwrap().push(self.clock.elapsed());
            let mut a = self.answers.lock().unwrap();
            let r = if a.len() > 1 {
                a.pop_front().unwrap()
            } else {
                a.front().cloned().unwrap()
            };
            Box::pin(async move { r })
        }
    }

    /// A response with a status and optional `Retry-After`.
    fn resp(status: u16, retry_after: Option<&str>) -> Result<Response, FetchError> {
        let mut headers = BTreeMap::new();
        if let Some(v) = retry_after {
            headers.insert("retry-after".to_string(), v.to_string());
        }
        Ok(Response {
            status,
            headers,
            body: String::new(),
        })
    }

    /// A client over scripted answers with default policy and zero jitter.
    fn client(answers: Vec<Result<Response, FetchError>>) -> (PoliteClient, Arc<Script>, FakeClock) {
        let clock = FakeClock::new(start());
        let script = Arc::new(Script {
            answers: Mutex::new(answers.into()),
            clock: clock.clone(),
            calls: Mutex::new(Vec::new()),
        });
        let limiter = Arc::new(Limiter::new(
            RateLimits::default(),
            Arc::new(clock.clone()),
            Arc::new(FixedJitter(0.0)),
        ));
        let c = PoliteClient::new(script.clone(), limiter, Arc::new(clock.clone()), RetryPolicy::default());
        (c, script, clock)
    }

    /// Request times as whole seconds.
    fn call_secs(s: &Script) -> Vec<u64> {
        s.calls.lock().unwrap().iter().map(Duration::as_secs).collect()
    }

    #[test]
    fn retry_after_parsing() {
        let now = start();
        assert_eq!(parse_retry_after(" 120 ", now), Some(Duration::from_secs(120)));
        assert_eq!(
            parse_retry_after("Mon, 07 Dec 2026 09:01:00 GMT", now),
            Some(Duration::from_secs(60))
        );
        assert_eq!(
            parse_retry_after("Mon, 07 Dec 2026 08:00:00 GMT", now),
            Some(Duration::ZERO)
        );
        assert_eq!(parse_retry_after("soon", now), None);
        assert_eq!(parse_retry_after("-5", now), None);
    }

    #[test]
    fn backoff_and_cooldown_math() {
        assert_eq!(default_backoff(0), Duration::from_secs(30));
        assert_eq!(default_backoff(1), Duration::from_secs(90));
        assert_eq!(default_backoff(7), Duration::from_secs(90));
        assert!(is_throttle(999) && is_throttle(503) && !is_throttle(500));

        let p = RetryPolicy::default();
        let h6 = start() + chrono::Duration::hours(6);
        assert_eq!(p.cooldown_until(start(), None), h6);
        assert_eq!(p.cooldown_until(start(), Some(Duration::from_secs(600))), h6);
        assert_eq!(
            p.cooldown_until(start(), Some(Duration::from_secs(8 * 3600))),
            start() + chrono::Duration::hours(8)
        );
        assert_eq!(RetryPolicy::from_config(2, 6.0), p);
        assert_eq!(RetryPolicy::from_config(1, f64::NAN).cooldown, Duration::ZERO);
    }

    /// A 200 goes straight through.
    #[tokio::test(start_paused = true)]
    async fn success_passes_through() {
        let (c, s, _) = client(vec![resp(200, None)]);
        assert_eq!(c.get("https://cvbankas.lt/x").await.unwrap().status, 200);
        assert_eq!(call_secs(&s), vec![0]);
    }

    /// Other errors (404, 500) are responses, not retried.
    #[tokio::test(start_paused = true)]
    async fn other_statuses_not_retried() {
        let (c, s, _) = client(vec![resp(500, None)]);
        assert_eq!(c.get("https://cvbankas.lt/x").await.unwrap().status, 500);
        assert_eq!(s.calls.lock().unwrap().len(), 1);
    }

    /// No Retry-After: wait 30 s, then 90 s, then succeed.
    #[tokio::test(start_paused = true)]
    async fn default_backoff_then_success() {
        let (c, s, _) = client(vec![resp(429, None), resp(503, None), resp(200, None)]);
        assert_eq!(c.get("https://cvbankas.lt/x").await.unwrap().status, 200);
        assert_eq!(call_secs(&s), vec![0, 30, 120]);
    }

    /// Retry-After in seconds or as a date is honoured.
    #[tokio::test(start_paused = true)]
    async fn honours_retry_after() {
        let (c, s, _) = client(vec![
            resp(429, Some("45")),
            resp(999, Some("Mon, 07 Dec 2026 09:02:00 GMT")),
            resp(200, None),
        ]);
        assert_eq!(c.get("https://www.linkedin.com/jobs").await.unwrap().status, 200);
        // 45 s, then until 09:02:00 = 120 s after start.
        assert_eq!(call_secs(&s), vec![0, 45, 120]);
    }

    /// Still throttled after 2 retries → cooldown of 6 h from the last answer.
    #[tokio::test(start_paused = true)]
    async fn gives_up_into_cooldown() {
        let (c, s, _) = client(vec![resp(429, None)]);
        let err = c.get("https://www.remoteok.com/api").await.unwrap_err();
        assert_eq!(call_secs(&s), vec![0, 30, 120]);
        assert_eq!(
            err,
            PoliteError::Cooldown {
                host: "remoteok.com".into(),
                status: 429,
                until: start() + chrono::Duration::seconds(120) + chrono::Duration::hours(6),
            }
        );
        assert_eq!(err.code(), "COOLDOWN");
    }

    /// Retry-After over 300 s → cooldown at once, no retry.
    #[tokio::test(start_paused = true)]
    async fn long_retry_after_cools_down_at_once() {
        let (c, s, _) = client(vec![resp(503, Some("36000"))]);
        let err = c.get("https://jobicy.com/api").await.unwrap_err();
        assert_eq!(s.calls.lock().unwrap().len(), 1);
        let PoliteError::Cooldown { until, .. } = err else {
            panic!("{err:?}")
        };
        assert_eq!(until, start() + chrono::Duration::hours(10));
    }

    /// Transport errors return at once; a bad URL never reaches the fetcher.
    #[tokio::test(start_paused = true)]
    async fn transport_errors_not_retried() {
        let (c, s, _) = client(vec![Err(FetchError::Timeout)]);
        assert_eq!(c.get("https://cvbankas.lt/x").await.unwrap_err().code(), "TIMEOUT");
        assert_eq!(c.get("nope").await.unwrap_err().code(), "BAD_URL");
        assert_eq!(s.calls.lock().unwrap().len(), 1);
    }

    /// A give-up is recorded and saved; later requests to that host (and its
    /// subdomains) are skipped without a request.
    #[tokio::test(start_paused = true)]
    async fn cooldown_recorded_and_host_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cooldown.json");
        let (c, s, _) = client(vec![resp(429, Some("3600"))]);
        let store = Arc::new(CooldownStore::empty(&path));
        let c = c.with_cooldowns(store.clone());
        assert_eq!(
            c.get("https://www.linkedin.com/a").await.unwrap_err().code(),
            "COOLDOWN"
        );
        let until = start() + chrono::Duration::hours(6);
        assert_eq!(store.paused_until("linkedin.com", start()), Some(until));
        assert!(std::fs::read_to_string(&path).unwrap().contains("linkedin.com"));

        let err = c.get("https://lt.linkedin.com/b").await.unwrap_err();
        assert_eq!(
            err,
            PoliteError::Paused {
                host: "lt.linkedin.com".into(),
                until
            }
        );
        assert_eq!(err.code(), "PAUSED_UNTIL");
        assert_eq!(s.calls.lock().unwrap().len(), 1, "no request to a cooled host");
    }

    /// A cooldown loaded from disk blocks the host until it ends.
    #[tokio::test(start_paused = true)]
    async fn loaded_cooldown_blocks_until_end() {
        let (c, s, clock) = client(vec![resp(200, None)]);
        let store = Arc::new(CooldownStore::empty("unused.json"));
        store.set("cvbankas.lt", start() + chrono::Duration::minutes(10));
        let c = c.with_cooldowns(store);
        assert_eq!(c.get("https://cvbankas.lt/x").await.unwrap_err().code(), "PAUSED_UNTIL");
        clock.sleep(Duration::from_secs(600)).await;
        assert_eq!(c.get("https://cvbankas.lt/x").await.unwrap().status, 200);
        assert_eq!(s.calls.lock().unwrap().len(), 1);
    }

    /// Back-offs, the cooldown and a skip are logged in order.
    #[tokio::test(start_paused = true)]
    async fn events_logged() {
        let (c, _, _) = client(vec![resp(429, None)]);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let utc = chrono::FixedOffset::east_opt(0).unwrap();
        let c = c
            .with_cooldowns(Arc::new(CooldownStore::empty("/nonexistent-dir-jf/c.json")))
            .with_log(Arc::new(move |e: NetEvent| sink.lock().unwrap().push(e.line(utc))));
        c.get("https://remoteok.com/api").await.unwrap_err();
        c.get("https://remoteok.com/api").await.unwrap_err();
        assert_eq!(
            *seen.lock().unwrap(),
            [
                "⏸ remoteok.com: HTTP 429, waiting 30 s…",
                "⏸ remoteok.com: HTTP 429, waiting 90 s…",
                "⏸ remoteok.com: HTTP 429, paused until 07.12 15:02",
                "⏸ remoteok.com: paused until 07.12 15:02, skipped",
            ]
        );
    }

    /// During a back-off the host stays held: a second request to the same
    /// host waits for it to finish plus the pause.
    #[tokio::test(start_paused = true)]
    async fn backoff_holds_the_host() {
        let (c, s, _) = client(vec![resp(429, None), resp(200, None)]);
        let c = Arc::new(c);
        let (a, b) = (c.clone(), c.clone());
        let t1 = tokio::spawn(async move { a.get("https://cvbankas.lt/1").await });
        tokio::task::yield_now().await;
        let t2 = tokio::spawn(async move { b.get("https://cvbankas.lt/2").await });
        t1.await.unwrap().unwrap();
        t2.await.unwrap().unwrap();
        // 0: 429, 30: 200, then 4 s pause → 34.
        assert_eq!(call_secs(&s), vec![0, 30, 34]);
    }
}
