//! Time for the polite-fetching code (plan task 3.1; CLAUDE.md "time comes in
//! through a `Clock` trait"): a monotonic clock for pauses, a wall clock for
//! cooldowns and `Retry-After` dates, and an async sleep.
//!
//! Both implementations sit on tokio's time, so tests run the real limiter
//! code under a **paused** tokio runtime (`#[tokio::test(start_paused =
//! true)]`): sleeps complete instantly, in correct order across concurrent
//! tasks, and nothing really waits.

use chrono::{DateTime, Utc};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::time::Instant;

/// A boxed, sendable sleep future.
pub type Sleep = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

/// The source of time for fetching.
pub trait Clock: Send + Sync {
    /// Monotonic now, for pauses between requests.
    fn now(&self) -> Instant;
    /// Wall-clock now, for cooldowns and `Retry-After` HTTP dates.
    fn wall(&self) -> DateTime<Utc>;
    /// Wait for `d`.
    fn sleep(&self, d: Duration) -> Sleep;
}

/// The real clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn wall(&self) -> DateTime<Utc> {
        Utc::now()
    }

    fn sleep(&self, d: Duration) -> Sleep {
        Box::pin(tokio::time::sleep(d))
    }
}

/// A test clock: tokio's (paused) time for `now`/`sleep`, a wall clock that
/// starts at a fixed instant and moves with tokio's time, and a record of
/// every requested sleep.
///
/// Use it under a paused runtime; outside one, its sleeps really wait.
#[derive(Debug, Clone)]
pub struct FakeClock {
    /// Shared state, so clones observe the same sleeps.
    inner: Arc<FakeInner>,
}

/// [`FakeClock`] state.
#[derive(Debug)]
struct FakeInner {
    /// Wall time at `start`.
    wall_start: DateTime<Utc>,
    /// Monotonic time when the clock was created.
    start: Instant,
    /// Every sleep requested, in order.
    sleeps: Mutex<Vec<Duration>>,
}

impl FakeClock {
    /// A clock whose wall time starts at `wall_start`.
    pub fn new(wall_start: DateTime<Utc>) -> Self {
        Self {
            inner: Arc::new(FakeInner {
                wall_start,
                start: Instant::now(),
                sleeps: Mutex::new(Vec::new()),
            }),
        }
    }

    /// Every sleep requested so far, in order.
    pub fn sleeps(&self) -> Vec<Duration> {
        self.inner.sleeps.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Time elapsed on this clock since it was created.
    pub fn elapsed(&self) -> Duration {
        Instant::now() - self.inner.start
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn wall(&self) -> DateTime<Utc> {
        let elapsed = chrono::Duration::from_std(self.elapsed()).unwrap_or(chrono::Duration::MAX);
        self.inner.wall_start + elapsed
    }

    fn sleep(&self, d: Duration) -> Sleep {
        self.inner.sleeps.lock().unwrap_or_else(PoisonError::into_inner).push(d);
        Box::pin(tokio::time::sleep(d))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use chrono::TimeZone;

    /// A fixed wall start.
    fn start() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 7, 9, 0, 0).unwrap()
    }

    /// Under a paused runtime, fake sleeps are recorded, advance both clocks
    /// and take no real time.
    #[tokio::test(start_paused = true)]
    async fn fake_clock_sleeps_virtually() {
        let real = std::time::Instant::now();
        let clock = FakeClock::new(start());
        let t0 = clock.now();
        clock.sleep(Duration::from_secs(4)).await;
        clock.sleep(Duration::from_secs(90)).await;
        assert_eq!(clock.now() - t0, Duration::from_secs(94));
        assert_eq!(clock.wall(), start() + chrono::Duration::seconds(94));
        assert_eq!(clock.sleeps(), vec![Duration::from_secs(4), Duration::from_secs(90)]);
        assert!(real.elapsed() < Duration::from_secs(1));
    }

    /// Concurrent sleeps overlap in virtual time (parallel hosts), and clones
    /// share the record.
    #[tokio::test(start_paused = true)]
    async fn fake_clock_concurrent_sleeps() {
        let clock = FakeClock::new(start());
        let (a, b) = (clock.clone(), clock.clone());
        let t0 = clock.now();
        tokio::join!(a.sleep(Duration::from_secs(12)), b.sleep(Duration::from_secs(6)));
        assert_eq!(clock.now() - t0, Duration::from_secs(12));
        let mut sleeps = clock.sleeps();
        sleeps.sort();
        assert_eq!(sleeps, vec![Duration::from_secs(6), Duration::from_secs(12)]);
    }

    /// The system clock works through the trait object, and its sleep honours
    /// a paused runtime too.
    #[tokio::test(start_paused = true)]
    async fn system_clock_via_dyn() {
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let t0 = clock.now();
        clock.sleep(Duration::from_secs(30)).await;
        assert_eq!(clock.now() - t0, Duration::from_secs(30));
        assert!(clock.wall() > start());
    }
}
