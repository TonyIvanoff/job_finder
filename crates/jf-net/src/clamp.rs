//! Rate settings, clamped to be at least as polite as the defaults (spec §4,
//! CLAUDE.md "never lower defaults"; plan task 3.6).
//!
//! - `rate.interval_seconds` ≥ 4; a larger legacy `delay_seconds` wins.
//! - Each `rate.per_host` pause ≥ the default pause for that host (its own
//!   default entry, a parent domain's, or the 4 s base). Default hosts the
//!   user did not list keep their defaults.
//! - `rate.jitter` ≥ 0.4.
//! - `rate.max_retries` ≤ 2 (more retries means more requests to a host that
//!   asked us to slow down).
//! - `rate.cooldown_hours` ≥ 6.
//!
//! Every change is reported as a [`NetEvent::Clamped`] warning.

use crate::events::NetEvent;
use crate::limiter::{DEFAULT_INTERVAL, DEFAULT_JITTER, RateLimits, host_key};
use crate::retry::{DEFAULT_COOLDOWN, DEFAULT_MAX_RETRIES, RetryPolicy};
use std::collections::BTreeMap;

/// Rate settings as stored in the config.
#[derive(Debug, Clone, PartialEq)]
pub struct RateSettings {
    /// `rate.interval_seconds`.
    pub interval_seconds: f64,
    /// `rate.per_host`, seconds by host name.
    pub per_host: BTreeMap<String, f64>,
    /// `rate.jitter`.
    pub jitter: f64,
    /// `rate.max_retries`.
    pub max_retries: u32,
    /// `rate.cooldown_hours`.
    pub cooldown_hours: f64,
    /// Legacy `delay_seconds`: used only if larger than the interval.
    pub delay_seconds: Option<f64>,
}

/// The clamped settings and what was changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Clamped {
    /// Limiter settings.
    pub limits: RateLimits,
    /// Retry settings.
    pub policy: RetryPolicy,
    /// One warning per changed value.
    pub warnings: Vec<NetEvent>,
}

/// `value` raised to `min`; non-finite counts as below. Records a warning.
fn at_least(key: &str, value: f64, min: f64, warnings: &mut Vec<NetEvent>) -> f64 {
    if value.is_finite() && value >= min {
        value
    } else {
        warnings.push(NetEvent::Clamped {
            key: key.to_string(),
            from: value,
            to: min,
        });
        min
    }
}

/// Clamp the settings to the defaults.
pub fn clamp_rate(s: &RateSettings) -> Clamped {
    let defaults = RateLimits::default();
    let mut warnings = Vec::new();

    let base = DEFAULT_INTERVAL.as_secs_f64();
    let mut interval = at_least("rate.interval_seconds", s.interval_seconds, base, &mut warnings);
    if let Some(d) = s.delay_seconds.filter(|d| d.is_finite() && *d > interval) {
        interval = d;
    }

    let mut per_host: BTreeMap<String, f64> = defaults
        .per_host
        .iter()
        .map(|(h, d)| (h.clone(), d.as_secs_f64()))
        .collect();
    for (host, secs) in &s.per_host {
        let key = host_key(host);
        let min = defaults.pause_for(&key).as_secs_f64();
        let v = at_least(&format!("rate.per_host.{key}"), *secs, min, &mut warnings);
        per_host.insert(key, v);
    }

    let jitter = at_least("rate.jitter", s.jitter, DEFAULT_JITTER, &mut warnings);

    let max_retries = if s.max_retries > DEFAULT_MAX_RETRIES {
        warnings.push(NetEvent::Clamped {
            key: "rate.max_retries".into(),
            from: f64::from(s.max_retries),
            to: f64::from(DEFAULT_MAX_RETRIES),
        });
        DEFAULT_MAX_RETRIES
    } else {
        s.max_retries
    };

    let min_hours = DEFAULT_COOLDOWN.as_secs_f64() / 3600.0;
    let hours = at_least("rate.cooldown_hours", s.cooldown_hours, min_hours, &mut warnings);

    Clamped {
        limits: RateLimits::from_seconds(interval, &per_host, jitter),
        policy: RetryPolicy::from_config(max_retries, hours),
        warnings,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use std::time::Duration;

    /// The default settings, as the config holds them.
    fn defaults() -> RateSettings {
        RateSettings {
            interval_seconds: 4.0,
            per_host: BTreeMap::from([
                ("linkedin.com".into(), 12.0),
                ("remoteok.com".into(), 15.0),
                ("himalayas.app".into(), 6.0),
                ("jobicy.com".into(), 6.0),
            ]),
            jitter: 0.4,
            max_retries: 2,
            cooldown_hours: 6.0,
            delay_seconds: None,
        }
    }

    #[test]
    fn defaults_pass_unchanged() {
        let c = clamp_rate(&defaults());
        assert!(c.warnings.is_empty(), "{:?}", c.warnings);
        assert_eq!(c.limits, RateLimits::default());
        assert_eq!(c.policy, RetryPolicy::default());
    }

    #[test]
    fn less_polite_values_are_raised() {
        let s = RateSettings {
            interval_seconds: 1.0,
            per_host: BTreeMap::from([
                ("www.linkedin.com".into(), 3.0),
                ("lt.linkedin.com".into(), 5.0),
                ("cvbankas.lt".into(), 2.0),
            ]),
            jitter: 0.0,
            max_retries: 10,
            cooldown_hours: 0.5,
            delay_seconds: None,
        };
        let c = clamp_rate(&s);
        assert_eq!(c.limits.interval, Duration::from_secs(4));
        assert_eq!(c.limits.pause_for("linkedin.com"), Duration::from_secs(12));
        assert_eq!(
            c.limits.pause_for("lt.linkedin.com"),
            Duration::from_secs(12),
            "parent default"
        );
        assert_eq!(c.limits.pause_for("cvbankas.lt"), Duration::from_secs(4));
        assert_eq!(
            c.limits.pause_for("remoteok.com"),
            Duration::from_secs(15),
            "default kept"
        );
        assert_eq!(c.limits.jitter, 0.4);
        assert_eq!(c.policy, RetryPolicy::default());
        let keys: Vec<_> = c
            .warnings
            .iter()
            .map(|w| match w {
                NetEvent::Clamped { key, .. } => key.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(
            keys,
            [
                "rate.interval_seconds",
                "rate.per_host.cvbankas.lt",
                "rate.per_host.lt.linkedin.com",
                "rate.per_host.linkedin.com",
                "rate.jitter",
                "rate.max_retries",
                "rate.cooldown_hours"
            ]
        );
    }

    #[test]
    fn more_polite_values_kept() {
        let mut s = defaults();
        s.interval_seconds = 8.0;
        s.per_host.insert("cvbankas.lt".into(), 20.0);
        s.jitter = 0.6;
        s.max_retries = 1;
        s.cooldown_hours = 12.0;
        let c = clamp_rate(&s);
        assert!(c.warnings.is_empty());
        assert_eq!(c.limits.interval, Duration::from_secs(8));
        assert_eq!(c.limits.pause_for("cvbankas.lt"), Duration::from_secs(20));
        assert_eq!(c.limits.jitter, 0.6);
        assert_eq!(c.policy.max_retries, 1);
        assert_eq!(c.policy.cooldown, Duration::from_secs(12 * 3600));
    }

    #[test]
    fn legacy_delay_only_makes_it_slower() {
        let mut s = defaults();
        s.delay_seconds = Some(10.0);
        assert_eq!(clamp_rate(&s).limits.interval, Duration::from_secs(10));
        s.delay_seconds = Some(1.0);
        assert_eq!(clamp_rate(&s).limits.interval, Duration::from_secs(4));
        s.delay_seconds = Some(f64::NAN);
        assert_eq!(clamp_rate(&s).limits.interval, Duration::from_secs(4));
    }

    #[test]
    fn non_finite_is_clamped() {
        let mut s = defaults();
        s.interval_seconds = f64::NAN;
        s.cooldown_hours = f64::INFINITY;
        let c = clamp_rate(&s);
        assert_eq!(c.limits.interval, Duration::from_secs(4));
        assert_eq!(c.policy.cooldown, Duration::from_secs(6 * 3600));
        assert_eq!(c.warnings.len(), 2);
    }
}
