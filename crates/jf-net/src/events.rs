//! Log events from polite fetching (spec §4, §5 progress; plan task 3.6).
//!
//! The fetching code reports what it does as [`NetEvent`]s through a
//! [`NetLog`] sink; the scan turns them into live log lines with
//! [`NetEvent::line`] (e.g. `⏸ remoteok.com: HTTP 429, waiting 30 s…`).
//! Times are shown as `DD.MM HH:MM` in the offset the caller passes.

use chrono::{DateTime, FixedOffset, Utc};
use std::sync::Arc;
use std::time::Duration;

/// Something the polite fetcher wants the user to see in the scan log.
#[derive(Debug, Clone, PartialEq)]
pub enum NetEvent {
    /// A host said "slow down"; waiting before a retry.
    BackOff {
        /// Host key.
        host: String,
        /// The "slow down" status.
        status: u16,
        /// How long we wait.
        wait: Duration,
    },
    /// A host kept saying "slow down"; it is paused.
    Cooldown {
        /// Host key.
        host: String,
        /// The last "slow down" status.
        status: u16,
        /// When it may be asked again.
        until: DateTime<Utc>,
    },
    /// A request was skipped because the host is paused.
    Skipped {
        /// Host key.
        host: String,
        /// When it may be asked again.
        until: DateTime<Utc>,
    },
    /// A rate setting was less polite than the default and was raised (or,
    /// for retries, lowered) to it.
    Clamped {
        /// Setting path, e.g. `rate.interval_seconds`.
        key: String,
        /// The configured value.
        from: f64,
        /// The value used.
        to: f64,
    },
}

/// A sink for [`NetEvent`]s, shared across tasks.
pub type NetLog = Arc<dyn Fn(NetEvent) + Send + Sync>;

/// A sink that drops every event.
pub fn no_log() -> NetLog {
    Arc::new(|_| {})
}

/// `DD.MM HH:MM` in the given offset.
pub fn short_time(t: DateTime<Utc>, offset: FixedOffset) -> String {
    t.with_timezone(&offset).format("%d.%m %H:%M").to_string()
}

/// Whole seconds, rounded up, for display.
fn secs_up(d: Duration) -> u64 {
    d.as_secs() + u64::from(d.subsec_nanos() > 0)
}

/// A number without a needless `.0`.
fn num(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e15 {
        format!("{x:.0}")
    } else {
        format!("{x}")
    }
}

impl NetEvent {
    /// The log line for this event, times shown in `offset`.
    pub fn line(&self, offset: FixedOffset) -> String {
        match self {
            Self::BackOff { host, status, wait } => {
                format!("⏸ {host}: HTTP {status}, waiting {} s…", secs_up(*wait))
            }
            Self::Cooldown { host, status, until } => {
                format!("⏸ {host}: HTTP {status}, paused until {}", short_time(*until, offset))
            }
            Self::Skipped { host, until } => {
                format!("⏸ {host}: paused until {}, skipped", short_time(*until, offset))
            }
            Self::Clamped { key, from, to } => {
                format!(
                    "⚠ {key} = {} is less polite than the default; using {}",
                    num(*from),
                    num(*to)
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use chrono::TimeZone;

    /// Fixed instant.
    fn t() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 7, 13, 5, 0).unwrap()
    }

    #[test]
    fn lines() {
        let utc = FixedOffset::east_opt(0).unwrap();
        let vilnius = FixedOffset::east_opt(2 * 3600).unwrap();
        let back = NetEvent::BackOff {
            host: "remoteok.com".into(),
            status: 429,
            wait: Duration::from_millis(29_500),
        };
        assert_eq!(back.line(utc), "⏸ remoteok.com: HTTP 429, waiting 30 s…");
        let cool = NetEvent::Cooldown {
            host: "linkedin.com".into(),
            status: 999,
            until: t(),
        };
        assert_eq!(cool.line(vilnius), "⏸ linkedin.com: HTTP 999, paused until 07.12 15:05");
        let skip = NetEvent::Skipped {
            host: "a.lt".into(),
            until: t(),
        };
        assert_eq!(skip.line(utc), "⏸ a.lt: paused until 07.12 13:05, skipped");
        let clamp = NetEvent::Clamped {
            key: "rate.jitter".into(),
            from: 0.1,
            to: 0.4,
        };
        assert_eq!(
            clamp.line(utc),
            "⚠ rate.jitter = 0.1 is less polite than the default; using 0.4"
        );
        let clamp = NetEvent::Clamped {
            key: "rate.interval_seconds".into(),
            from: 1.0,
            to: 4.0,
        };
        assert_eq!(
            clamp.line(utc),
            "⚠ rate.interval_seconds = 1 is less polite than the default; using 4"
        );
    }

    #[test]
    fn no_log_accepts_events() {
        let log = no_log();
        log(NetEvent::Skipped {
            host: "x".into(),
            until: t(),
        });
    }
}
