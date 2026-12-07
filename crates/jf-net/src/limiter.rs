//! Per-host rate limiter (spec §4, plan task 3.3).
//!
//! - Hosts are keyed without a leading `www.`, lowercase.
//! - Each host has a pause: an exact match in the per-host table, else the
//!   longest table entry the host ends with (`lt.linkedin.com` →
//!   `linkedin.com`), else the base interval (4 s).
//! - Before each request after the first, the limiter waits until
//!   `pause × (1 + r × jitter)` has passed since the previous request to that
//!   host **finished** (`r` in `[0, 1)`, drawn per request). The first request
//!   to a host goes immediately.
//! - Only one request per host is in flight: a [`Permit`] holds the host until
//!   it is dropped. Different hosts never wait for each other.
//!
//! Time comes from a [`Clock`] and randomness from a [`Jitter`], so tests run
//! under paused tokio time with fixed jitter.

use crate::clock::Clock;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::sync::OwnedMutexGuard;
use tokio::time::Instant;

/// Default base pause between requests to the same host (spec §4).
pub const DEFAULT_INTERVAL: Duration = Duration::from_secs(4);

/// Default jitter fraction: up to +40 % on each pause (spec §4).
pub const DEFAULT_JITTER: f64 = 0.4;

/// Default per-host pauses in seconds (spec §4).
pub const DEFAULT_PER_HOST: [(&str, u64); 4] = [
    ("linkedin.com", 12),
    ("remoteok.com", 15),
    ("himalayas.app", 6),
    ("jobicy.com", 6),
];

/// The pause settings the limiter uses.
#[derive(Debug, Clone, PartialEq)]
pub struct RateLimits {
    /// Pause for hosts with no per-host entry.
    pub interval: Duration,
    /// Pauses by host key (no `www.`, lowercase).
    pub per_host: BTreeMap<String, Duration>,
    /// Jitter fraction added to each pause (`0.4` = up to +40 %).
    pub jitter: f64,
}

impl Default for RateLimits {
    fn default() -> Self {
        Self {
            interval: DEFAULT_INTERVAL,
            per_host: DEFAULT_PER_HOST
                .iter()
                .map(|(h, s)| ((*h).to_string(), Duration::from_secs(*s)))
                .collect(),
            jitter: DEFAULT_JITTER,
        }
    }
}

impl RateLimits {
    /// Limits from seconds as stored in the config. Host names are normalised
    /// with [`host_key`]; negative or non-finite values become zero (clamping
    /// to the defaults is the caller's job, task 3.6).
    pub fn from_seconds(interval: f64, per_host: &BTreeMap<String, f64>, jitter: f64) -> Self {
        Self {
            interval: secs(interval),
            per_host: per_host.iter().map(|(h, s)| (host_key(h), secs(*s))).collect(),
            jitter: if jitter.is_finite() { jitter.max(0.0) } else { 0.0 },
        }
    }

    /// The base pause for a host key: exact entry, else the longest entry the
    /// host is a subdomain of, else the base interval.
    pub fn pause_for(&self, key: &str) -> Duration {
        if let Some(d) = self.per_host.get(key) {
            return *d;
        }
        self.per_host
            .iter()
            .filter(|(h, _)| is_subdomain(key, h))
            .max_by_key(|(h, _)| h.len())
            .map_or(self.interval, |(_, d)| *d)
    }

    /// The pause with jitter applied for a unit random value `r` (clamped to
    /// `[0, 1]`).
    pub fn jittered(&self, key: &str, r: f64) -> Duration {
        let r = if r.is_finite() { r.clamp(0.0, 1.0) } else { 0.0 };
        self.pause_for(key).mul_f64(1.0 + r * self.jitter)
    }
}

/// Seconds as a duration; negative or non-finite → zero.
fn secs(s: f64) -> Duration {
    if s.is_finite() && s > 0.0 {
        Duration::try_from_secs_f64(s).unwrap_or(Duration::MAX)
    } else {
        Duration::ZERO
    }
}

/// Whether `host` is a proper subdomain of `parent` (`a.b.com` of `b.com`).
pub(crate) fn is_subdomain(host: &str, parent: &str) -> bool {
    host.len() > parent.len() && host.ends_with(parent) && host.as_bytes()[host.len() - parent.len() - 1] == b'.'
}

/// The limiter key for a host: lowercase, trailing dot and leading `www.`
/// removed.
pub fn host_key(host: &str) -> String {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    match h.strip_prefix("www.") {
        Some(rest) if !rest.is_empty() => rest.to_string(),
        _ => h,
    }
}

/// The limiter key for a URL, or `None` if it has no host.
pub fn url_host_key(url: &str) -> Option<String> {
    let parsed = reqwest::Url::parse(url).ok()?;
    parsed.host_str().map(host_key)
}

/// A source of unit random values for jitter.
pub trait Jitter: Send + Sync {
    /// A value in `[0, 1)`.
    fn unit(&self) -> f64;
}

/// Real randomness.
#[derive(Debug, Clone, Copy, Default)]
pub struct RandomJitter;

impl Jitter for RandomJitter {
    fn unit(&self) -> f64 {
        rand::random::<f64>()
    }
}

/// A fixed value, for tests.
#[derive(Debug, Clone, Copy)]
pub struct FixedJitter(pub f64);

impl Jitter for FixedJitter {
    fn unit(&self) -> f64 {
        self.0
    }
}

/// Per-host state.
#[derive(Debug, Default)]
struct HostSlot {
    /// When the last request to this host finished.
    last_done: Option<Instant>,
}

/// The per-host limiter. Share it (`Arc`) across all source tasks of a scan.
pub struct Limiter {
    /// Pause settings.
    limits: RateLimits,
    /// Time source.
    clock: Arc<dyn Clock>,
    /// Random source for jitter.
    jitter: Arc<dyn Jitter>,
    /// One async lock per host key; holding it = a request in flight.
    hosts: Mutex<HashMap<String, Arc<tokio::sync::Mutex<HostSlot>>>>,
}

impl std::fmt::Debug for Limiter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Limiter")
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

impl Limiter {
    /// A limiter with the given settings, clock and jitter source.
    pub fn new(limits: RateLimits, clock: Arc<dyn Clock>, jitter: Arc<dyn Jitter>) -> Self {
        Self {
            limits,
            clock,
            jitter,
            hosts: Mutex::new(HashMap::new()),
        }
    }

    /// The settings in use.
    pub fn limits(&self) -> &RateLimits {
        &self.limits
    }

    /// Wait for the host's turn and its pause, then return a permit. The
    /// request should be made while the permit is held; dropping it marks the
    /// request finished.
    pub async fn acquire(&self, host: &str) -> Permit {
        let key = host_key(host);
        let slot = {
            let mut hosts = self.hosts.lock().unwrap_or_else(PoisonError::into_inner);
            Arc::clone(hosts.entry(key.clone()).or_default())
        };
        let guard = slot.lock_owned().await;
        if let Some(last) = guard.last_done {
            let pause = self.limits.jittered(&key, self.jitter.unit());
            let ready = last + pause;
            let now = self.clock.now();
            if ready > now {
                self.clock.sleep(ready - now).await;
            }
        }
        Permit {
            guard,
            clock: Arc::clone(&self.clock),
        }
    }
}

/// The right to make one request to a host. Dropping it records the finish
/// time and lets the next request to that host start its pause.
pub struct Permit {
    /// The held host slot.
    guard: OwnedMutexGuard<HostSlot>,
    /// Clock for the finish time.
    clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for Permit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Permit").finish_non_exhaustive()
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.guard.last_done = Some(self.clock.now());
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::clock::FakeClock;
    use chrono::TimeZone;

    /// A fake clock at a fixed wall start.
    fn clock() -> FakeClock {
        FakeClock::new(chrono::Utc.with_ymd_and_hms(2026, 12, 7, 9, 0, 0).unwrap())
    }

    /// A default-limits limiter with fixed jitter.
    fn limiter(c: &FakeClock, r: f64) -> Arc<Limiter> {
        Arc::new(Limiter::new(
            RateLimits::default(),
            Arc::new(c.clone()),
            Arc::new(FixedJitter(r)),
        ))
    }

    #[test]
    fn host_keys() {
        assert_eq!(host_key("www.CVBankas.lt"), "cvbankas.lt");
        assert_eq!(host_key("lt.linkedin.com."), "lt.linkedin.com");
        assert_eq!(host_key("www."), "www");
        assert_eq!(host_key("www.x"), "x");
        assert_eq!(
            url_host_key("https://www.remoteok.com/api?x=1").as_deref(),
            Some("remoteok.com")
        );
        assert_eq!(url_host_key("not a url"), None);
    }

    #[test]
    fn pause_lookup() {
        let l = RateLimits::default();
        assert_eq!(l.pause_for("linkedin.com"), Duration::from_secs(12));
        assert_eq!(l.pause_for("lt.linkedin.com"), Duration::from_secs(12));
        assert_eq!(l.pause_for("notlinkedin.com"), Duration::from_secs(4));
        assert_eq!(l.pause_for("remoteok.com"), Duration::from_secs(15));
        assert_eq!(l.pause_for("cvbankas.lt"), Duration::from_secs(4));

        let mut l = l;
        l.per_host.insert("eu.linkedin.com".into(), Duration::from_secs(20));
        assert_eq!(
            l.pause_for("x.eu.linkedin.com"),
            Duration::from_secs(20),
            "longest suffix wins"
        );
    }

    #[test]
    fn jitter_bounds() {
        let l = RateLimits::default();
        assert_eq!(l.jittered("cvbankas.lt", 0.0), Duration::from_secs(4));
        assert_eq!(l.jittered("cvbankas.lt", 1.0), Duration::from_millis(5600));
        assert_eq!(l.jittered("linkedin.com", 0.5), Duration::from_millis(14_400));
        assert_eq!(l.jittered("cvbankas.lt", 7.0), Duration::from_millis(5600), "clamped");
        assert_eq!(l.jittered("cvbankas.lt", f64::NAN), Duration::from_secs(4));
    }

    #[test]
    fn from_seconds_normalises() {
        let per = BTreeMap::from([("WWW.Example.com".to_string(), 9.5), ("bad.com".to_string(), -3.0)]);
        let l = RateLimits::from_seconds(f64::NAN, &per, -1.0);
        assert_eq!(l.interval, Duration::ZERO);
        assert_eq!(l.per_host.get("example.com"), Some(&Duration::from_millis(9500)));
        assert_eq!(l.per_host.get("bad.com"), Some(&Duration::ZERO));
        assert_eq!(l.jitter, 0.0);
    }

    #[test]
    fn random_jitter_in_unit_range() {
        for _ in 0..1000 {
            let r = RandomJitter.unit();
            assert!((0.0..1.0).contains(&r));
        }
    }

    /// First request is immediate; later ones wait the jittered pause after
    /// the previous request finished.
    #[tokio::test(start_paused = true)]
    async fn first_immediate_then_pause() {
        let c = clock();
        let lim = limiter(&c, 0.5);
        let t0 = c.now();
        drop(lim.acquire("www.cvbankas.lt").await);
        assert_eq!(c.now() - t0, Duration::ZERO);
        drop(lim.acquire("cvbankas.lt").await);
        assert_eq!(c.now() - t0, Duration::from_millis(4800));
        // A slow request: the pause counts from when it finished.
        let p = lim.acquire("cvbankas.lt").await;
        c.sleep(Duration::from_secs(10)).await;
        drop(p);
        let t1 = c.now();
        drop(lim.acquire("cvbankas.lt").await);
        assert_eq!(c.now() - t1, Duration::from_millis(4800));
    }

    /// No sleep if the pause already passed while doing other work.
    #[tokio::test(start_paused = true)]
    async fn no_wait_when_pause_elapsed() {
        let c = clock();
        let lim = limiter(&c, 1.0);
        drop(lim.acquire("jobicy.com").await);
        c.sleep(Duration::from_secs(60)).await;
        let t = c.now();
        drop(lim.acquire("jobicy.com").await);
        assert_eq!(c.now(), t);
    }

    /// Jitter stays within [pause, pause × 1.4] for the default hosts.
    #[tokio::test(start_paused = true)]
    async fn pauses_within_bounds() {
        for (host, base) in [
            ("cvbankas.lt", 4u64),
            ("linkedin.com", 12),
            ("remoteok.com", 15),
            ("himalayas.app", 6),
        ] {
            let c = clock();
            let lim = Arc::new(Limiter::new(
                RateLimits::default(),
                Arc::new(c.clone()),
                Arc::new(RandomJitter),
            ));
            for _ in 0..20 {
                drop(lim.acquire(host).await);
            }
            let sleeps = c.sleeps();
            assert_eq!(sleeps.len(), 19, "{host}");
            let lo = Duration::from_secs(base);
            let hi = lo.mul_f64(1.4);
            for s in sleeps {
                assert!(s >= lo && s <= hi, "{host}: {s:?}");
            }
        }
    }

    /// Two tasks on one host never overlap: the second waits for the first
    /// to finish, then for the pause.
    #[tokio::test(start_paused = true)]
    async fn serial_per_host() {
        let c = clock();
        let lim = limiter(&c, 0.0);
        let in_flight = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let max_seen = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let t0 = c.now();
        let mut tasks = Vec::new();
        for _ in 0..3 {
            let (lim, c, f, m) = (lim.clone(), c.clone(), in_flight.clone(), max_seen.clone());
            tasks.push(tokio::spawn(async move {
                let _p = lim.acquire("www.linkedin.com").await;
                let n = f.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                m.fetch_max(n, std::sync::atomic::Ordering::SeqCst);
                c.sleep(Duration::from_secs(1)).await;
                f.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            }));
        }
        for t in tasks {
            t.await.unwrap();
        }
        assert_eq!(max_seen.load(std::sync::atomic::Ordering::SeqCst), 1);
        // 3 × 1 s request + 2 × 12 s pause.
        assert_eq!(c.now() - t0, Duration::from_secs(27));
    }

    /// Different hosts run in parallel and don't add up their pauses.
    #[tokio::test(start_paused = true)]
    async fn parallel_across_hosts() {
        let c = clock();
        let lim = limiter(&c, 0.0);
        let t0 = c.now();
        let run = |host: &'static str| {
            let lim = lim.clone();
            async move {
                for _ in 0..3 {
                    drop(lim.acquire(host).await);
                }
            }
        };
        tokio::join!(run("linkedin.com"), run("remoteok.com"), run("cvbankas.lt"));
        // Slowest host: remoteok, 2 × 15 s.
        assert_eq!(c.now() - t0, Duration::from_secs(30));
    }
}
