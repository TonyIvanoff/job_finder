//! Settings whitelist and validation — spec §8, plan task 1.1.4.
//!
//! Two pure guards around the settings save path (plan 8.4,
//! `save_settings { patch }`):
//!
//! 1. [`check_whitelist`] — a patch may only touch the keys of the spec §8
//!    table ([`SETTINGS_KEYS`]). Advanced config-file-only keys (`rate.*`,
//!    most of `profile.*`, `salary.unknown_score`, `locations`, …) are
//!    rejected with [`SettingsError::NotWhitelisted`].
//! 2. [`validate_config`] — the value rules the typed [`Config`] cannot
//!    express: regions non-empty, keyword/custom-skill counts and lengths,
//!    thresholds 0–1, salary bounds and target ≥ min, portal limits
//!    (spec §3.2). Closed sets (`ui_lang` ∈ en/lt/ru, `regions` ⊆ lt/eu,
//!    `sites`) are already enforced by deserialization and are not re-checked.
//!
//! The save path composes them: `check_whitelist(patch)` → merge the patch
//! into the overrides → [`Overrides::config`](crate::overrides::Overrides::config)
//! → [`validate_config`] → save only when all three succeed.
//!
//! Every error carries a stable [`code`](SettingsError::code) the UI
//! translates; the offending key and the limits travel with it as details.

use serde_json::{Map, Value};
use thiserror::Error;

use crate::config::{Config, UI_SCALE_MAX, UI_SCALE_MIN};

/// Max search queries (spec §8).
pub const MAX_KEYWORDS: usize = 25;
/// Max length of one search query, in characters (spec §8).
pub const MAX_KEYWORD_LEN: usize = 60;
/// Max user-typed skills & abilities (spec §8).
pub const MAX_CUSTOM_SKILLS: usize = 60;
/// Max own portals (spec §3.2).
pub const MAX_PORTALS: usize = 30;
/// Max length of a portal name, in characters (spec §3.2).
pub const MAX_SOURCE_NAME: usize = 40;
/// Max length of a portal link pattern, in characters (spec §3.2).
pub const MAX_SOURCE_PATTERN: usize = 80;
/// Max length of a portal id, in characters (spec §3.2).
pub const MAX_SOURCE_ID: usize = 12;

/// The settings editable from the UI — exactly the rows of the spec §8 table.
/// The "Daily scan" row is the OS scheduler, not a config key. Everything
/// listed under "Advanced (config file only)" is deliberately absent; the
/// `profile.*` exception is `profile.custom_skills`, which the table lists.
pub const SETTINGS_KEYS: [&str; 17] = [
    "ui_lang",
    "ui_scale",
    "regions",
    "keywords",
    "profile.custom_skills",
    "exclude",
    "min_score",
    "min_fit",
    "salary.min",
    "salary.target",
    "salary.max",
    "salary.include_unknown",
    "new_window_hours",
    "max_age_days",
    "strict_eu_eligibility",
    "sites",
    "custom_sources",
];

/// Why a settings patch or an effective config was rejected.
///
/// Every variant maps to a stable [`code`](Self::code) the UI translates;
/// the fields carry the details (offending key, limits, index).
#[derive(Debug, Clone, PartialEq, Error)]
pub enum SettingsError {
    /// A patch key is not editable from the settings UI (spec §8 whitelist).
    #[error("`{key}` is not a settings key")]
    NotWhitelisted {
        /// The offending dotted path.
        key: String,
    },
    /// No region selected — spec §8: at least one required.
    #[error("at least one region is required")]
    NoRegions,
    /// Too many items for a list-valued setting.
    #[error("`{key}` has at most {max} items")]
    TooMany {
        /// The dotted path of the setting.
        key: String,
        /// The allowed maximum item count.
        max: usize,
    },
    /// A string is longer than allowed, counted in characters.
    #[error("`{key}` has at most {max} characters")]
    TooLong {
        /// The dotted path of the setting (e.g. `custom_sources.name`).
        key: String,
        /// The allowed maximum length.
        max: usize,
    },
    /// A number is outside its allowed (inclusive) interval.
    #[error("`{key}` must be between {min} and {max}")]
    OutOfRange {
        /// The dotted path of the setting.
        key: String,
        /// The allowed minimum.
        min: f64,
        /// The allowed maximum (`inf` = no upper bound, e.g. salary).
        max: f64,
    },
    /// `salary.target` below `salary.min` — spec §8: target forced ≥ min.
    #[error("salary target must be at least salary min")]
    SalaryTargetBelowMin,
    /// A portal id is not 1–12 lowercase alphanumerics (spec §3.2).
    #[error("portal #{index} has a bad id `{id}`")]
    BadSourceId {
        /// Zero-based index of the offending portal.
        index: usize,
        /// The offending id.
        id: String,
    },
}

impl SettingsError {
    /// The stable code sent to the UI alongside the details (CLAUDE.md
    /// "Errors"); the UI translates the code, never the message.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotWhitelisted { .. } => "NOT_WHITELISTED",
            Self::NoRegions => "NO_REGIONS",
            Self::TooMany { .. } => "TOO_MANY",
            Self::TooLong { .. } => "TOO_LONG",
            Self::OutOfRange { .. } => "OUT_OF_RANGE",
            Self::SalaryTargetBelowMin => "SALARY_TARGET_BELOW_MIN",
            Self::BadSourceId { .. } => "BAD_SOURCE_ID",
        }
    }
}

/// Check a `save_settings` patch against [`SETTINGS_KEYS`]: every leaf path
/// must be a whitelisted settings key. Nested objects are walked (`salary`
/// → `salary.min`); list items are values, not keys; an empty object at a
/// non-leaf path fails on that path itself. A non-whitelisted key holding an
/// object is reported at its failing leaf (`profile.skill_groups.support`).
/// The first offending path is reported (keys iterate in sorted order, so
/// the error is deterministic).
///
/// A non-object patch carries no keys and passes; the merge step deals with
/// whatever it means.
pub fn check_whitelist(patch: &Value) -> Result<(), SettingsError> {
    let Value::Object(map) = patch else {
        return Ok(());
    };
    check_keys(map, "")
}

/// Recursive half of [`check_whitelist`]: `prefix` is the dotted path of the
/// object being walked (empty at the top level).
fn check_keys(map: &Map<String, Value>, prefix: &str) -> Result<(), SettingsError> {
    for (key, value) in map {
        let path = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        match value {
            // Non-empty nested objects are walked; every leaf inside them
            // must be whitelisted too. An empty object has no leaves, so
            // its own path is checked as-is.
            Value::Object(child) if !child.is_empty() => check_keys(child, &path)?,
            _ if SETTINGS_KEYS.contains(&path.as_str()) => {}
            _ => return Err(SettingsError::NotWhitelisted { key: path }),
        }
    }
    Ok(())
}

/// Longest "skip ads older than" limit, in days (spec §8).
pub const MAX_AGE_DAYS_LIMIT: u32 = 365;

/// Validate an effective config against the spec §8 value rules and the
/// spec §3.2 portal limits.
///
/// Checks run in a fixed order (regions → keywords → custom skills →
/// thresholds → salary → portals) so the first error is deterministic.
/// Closed sets and numeric types are enforced by the [`Config`] schema and
/// not re-checked here — e.g. `new_window_hours` is a `u32`, so its lower
/// bound holds by construction.
pub fn validate_config(cfg: &Config) -> Result<(), SettingsError> {
    // §8: regions — at least one required.
    if cfg.regions.is_empty() {
        return Err(SettingsError::NoRegions);
    }
    // §8: search queries — max [`MAX_KEYWORDS`], each ≤ [`MAX_KEYWORD_LEN`]
    // characters (Lithuanian diacritics count as one).
    if cfg.keywords.len() > MAX_KEYWORDS {
        return Err(SettingsError::TooMany {
            key: "keywords".to_string(),
            max: MAX_KEYWORDS,
        });
    }
    if cfg
        .keywords
        .iter()
        .any(|keyword| keyword.chars().count() > MAX_KEYWORD_LEN)
    {
        return Err(SettingsError::TooLong {
            key: "keywords".to_string(),
            max: MAX_KEYWORD_LEN,
        });
    }
    // §8: skills & abilities — max [`MAX_CUSTOM_SKILLS`].
    if cfg.profile.custom_skills.len() > MAX_CUSTOM_SKILLS {
        return Err(SettingsError::TooMany {
            key: "profile.custom_skills".to_string(),
            max: MAX_CUSTOM_SKILLS,
        });
    }
    // §8: interface scale — 85–125 %.
    check_interval("ui_scale", cfg.ui_scale, UI_SCALE_MIN, UI_SCALE_MAX)?;
    // §8: score and fit thresholds — numbers 0–1.
    check_interval("min_score", cfg.min_score, 0.0, 1.0)?;
    check_interval("min_fit", cfg.min_fit, 0.0, 1.0)?;
    // §8: skip ads older than — 0 (no limit) to 365 days.
    check_interval(
        "max_age_days",
        f64::from(cfg.max_age_days),
        0.0,
        f64::from(MAX_AGE_DAYS_LIMIT),
    )?;
    // §8: salary — € gross per month, 0 = no limit, target ≥ min.
    check_interval("salary.min", cfg.salary.min, 0.0, f64::INFINITY)?;
    check_interval("salary.target", cfg.salary.target, 0.0, f64::INFINITY)?;
    check_interval("salary.max", cfg.salary.max, 0.0, f64::INFINITY)?;
    if cfg.salary.target < cfg.salary.min {
        return Err(SettingsError::SalaryTargetBelowMin);
    }
    // §3.2: own portals — max [`MAX_PORTALS`]; per portal: id of 1–12
    // lowercase alphanumerics, name ≤ [`MAX_SOURCE_NAME`] characters,
    // pattern ≤ [`MAX_SOURCE_PATTERN`] characters (`None` = auto-detected).
    if cfg.custom_sources.len() > MAX_PORTALS {
        return Err(SettingsError::TooMany {
            key: "custom_sources".to_string(),
            max: MAX_PORTALS,
        });
    }
    for (index, source) in cfg.custom_sources.iter().enumerate() {
        if !is_source_id(&source.id) {
            return Err(SettingsError::BadSourceId {
                index,
                id: source.id.clone(),
            });
        }
        if source.name.chars().count() > MAX_SOURCE_NAME {
            return Err(SettingsError::TooLong {
                key: "custom_sources.name".to_string(),
                max: MAX_SOURCE_NAME,
            });
        }
        if let Some(pattern) = &source.pattern
            && pattern.chars().count() > MAX_SOURCE_PATTERN
        {
            return Err(SettingsError::TooLong {
                key: "custom_sources.pattern".to_string(),
                max: MAX_SOURCE_PATTERN,
            });
        }
    }
    Ok(())
}

/// Inclusive-interval check helper for [`validate_config`].
fn check_interval(key: &str, value: f64, min: f64, max: f64) -> Result<(), SettingsError> {
    if (min..=max).contains(&value) {
        Ok(())
    } else {
        Err(SettingsError::OutOfRange {
            key: key.to_string(),
            min,
            max,
        })
    }
}

/// The portal-id rule (spec §3.2): 1–[`MAX_SOURCE_ID`] lowercase alphanumerics.
fn is_source_id(id: &str) -> bool {
    (1..=MAX_SOURCE_ID).contains(&id.chars().count())
        && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::config::{CustomSource, Region};
    use serde_json::json;

    /// A patch exercising every whitelisted key at once (spec §8 table).
    fn full_patch() -> Value {
        json!({
            "ui_lang": "lt",
            "ui_scale": 1.1,
            "regions": ["lt", "eu"],
            "keywords": ["rust"],
            "exclude": ["junior"],
            "min_score": 0.5,
            "min_fit": 0.4,
            "salary": {"min": 1500, "target": 3000, "max": 0, "include_unknown": true},
            "new_window_hours": 24,
            "max_age_days": 30,
            "strict_eu_eligibility": false,
            "sites": ["cvbankas", "jobicy"],
            "custom_sources": [],
            "profile": {"custom_skills": ["Jūra ėjimas"]},
        })
    }

    /// A custom portal with sane values; the test varies id/name/pattern.
    fn source(id: &str, name: &str, pattern: Option<&str>) -> CustomSource {
        CustomSource {
            id: id.to_string(),
            name: name.to_string(),
            url: "https://example.com/jobs".to_string(),
            pattern: pattern.map(str::to_string),
            region: Region::Lt,
            enabled: true,
        }
    }

    #[test]
    fn whitelist_accepts_every_spec_key() {
        assert!(check_whitelist(&full_patch()).is_ok());
        // Single leaves, including the nested whitelisted profile key.
        assert!(check_whitelist(&json!({"min_score": 0.6})).is_ok());
        assert!(check_whitelist(&json!({"salary": {"target": 3500}})).is_ok());
        assert!(check_whitelist(&json!({"profile": {"custom_skills": ["x"]}})).is_ok());
    }

    #[test]
    fn whitelist_rejects_advanced_and_unknown_keys() {
        // Advanced config-file-only keys (spec §8).
        assert_eq!(
            check_whitelist(&json!({"locations": ["vilnius"]})),
            Err(SettingsError::NotWhitelisted {
                key: "locations".to_string()
            })
        );
        // A non-whitelisted key whose value is an object is walked to its
        // failing leaf.
        assert_eq!(
            check_whitelist(&json!({"profile": {"skill_groups": {"support": ["helpdesk"]}}})),
            Err(SettingsError::NotWhitelisted {
                key: "profile.skill_groups.support".to_string()
            })
        );
        assert_eq!(
            check_whitelist(&json!({"salary": {"unknown_score": 0.3}})),
            Err(SettingsError::NotWhitelisted {
                key: "salary.unknown_score".to_string()
            })
        );
        assert_eq!(
            check_whitelist(&json!({"rate": {"interval_seconds": 5.0}})),
            Err(SettingsError::NotWhitelisted {
                key: "rate.interval_seconds".to_string()
            })
        );
        // Unknown keys; an empty object at a non-leaf path fails on that
        // path itself; an object where a list belongs fails on the child.
        assert_eq!(
            check_whitelist(&json!({"nope": 1})),
            Err(SettingsError::NotWhitelisted {
                key: "nope".to_string()
            })
        );
        assert_eq!(
            check_whitelist(&json!({"salary": {}})),
            Err(SettingsError::NotWhitelisted {
                key: "salary".to_string()
            })
        );
        assert_eq!(
            check_whitelist(&json!({"sites": {"cvbankas": true}})),
            Err(SettingsError::NotWhitelisted {
                key: "sites.cvbankas".to_string()
            })
        );
        // A whitelisted key mixed with a bad one reports the bad one.
        assert_eq!(
            check_whitelist(&json!({"min_score": 0.5, "locations": []})),
            Err(SettingsError::NotWhitelisted {
                key: "locations".to_string()
            })
        );
    }

    #[test]
    fn whitelist_allows_empty_and_non_object_patches() {
        assert!(check_whitelist(&json!({})).is_ok());
        assert!(check_whitelist(&json!(5)).is_ok());
        assert!(check_whitelist(&json!(["cvbankas"])).is_ok());
        assert!(check_whitelist(&Value::Null).is_ok());
        // List items are values, not keys.
        assert!(check_whitelist(&json!({"keywords": ["a", "b"]})).is_ok());
    }

    #[test]
    fn default_config_passes_validation() {
        assert!(validate_config(&Config::default()).is_ok());
    }

    #[test]
    fn regions_required() {
        let mut cfg = Config::default();
        cfg.regions.clear();
        assert_eq!(validate_config(&cfg), Err(SettingsError::NoRegions));
        cfg.regions = vec![Region::Eu];
        assert!(validate_config(&cfg).is_ok());
    }

    #[test]
    fn keyword_count_and_length_limits() {
        let mut cfg = Config {
            keywords: (0..MAX_KEYWORDS).map(|i| format!("kw{i}")).collect(),
            ..Default::default()
        };
        assert!(validate_config(&cfg).is_ok());
        cfg.keywords.push("one-too-many".to_string());
        assert_eq!(
            validate_config(&cfg),
            Err(SettingsError::TooMany {
                key: "keywords".to_string(),
                max: MAX_KEYWORDS
            })
        );
        // Length counts characters, not bytes — Lithuanian diacritics are one
        // character each. Exactly at the limit passes, one over fails.
        cfg.keywords = vec!["ė".repeat(MAX_KEYWORD_LEN)];
        assert!(validate_config(&cfg).is_ok());
        cfg.keywords = vec!["ė".repeat(MAX_KEYWORD_LEN + 1)];
        assert_eq!(
            validate_config(&cfg),
            Err(SettingsError::TooLong {
                key: "keywords".to_string(),
                max: MAX_KEYWORD_LEN
            })
        );
    }

    #[test]
    fn custom_skills_limit() {
        let mut cfg = Config::default();
        cfg.profile.custom_skills = (0..MAX_CUSTOM_SKILLS).map(|i| format!("s{i}")).collect();
        assert!(validate_config(&cfg).is_ok());
        cfg.profile.custom_skills.push("one-too-many".to_string());
        assert_eq!(
            validate_config(&cfg),
            Err(SettingsError::TooMany {
                key: "profile.custom_skills".to_string(),
                max: MAX_CUSTOM_SKILLS
            })
        );
    }

    #[test]
    fn thresholds_must_be_in_zero_one() {
        let mut cfg = Config {
            min_score: 0.0,
            min_fit: 1.0,
            ..Default::default()
        };
        assert!(validate_config(&cfg).is_ok());
        cfg.min_score = 1.5;
        assert_eq!(
            validate_config(&cfg),
            Err(SettingsError::OutOfRange {
                key: "min_score".to_string(),
                min: 0.0,
                max: 1.0
            })
        );
        cfg.min_score = 0.5;
        cfg.min_fit = -0.1;
        assert_eq!(
            validate_config(&cfg),
            Err(SettingsError::OutOfRange {
                key: "min_fit".to_string(),
                min: 0.0,
                max: 1.0
            })
        );
    }

    #[test]
    fn max_age_is_0_to_365_days() {
        for ok in [0, 30, 365] {
            let cfg = Config {
                max_age_days: ok,
                ..Default::default()
            };
            assert!(validate_config(&cfg).is_ok(), "{ok}");
        }
        let cfg = Config {
            max_age_days: 366,
            ..Default::default()
        };
        assert_eq!(
            validate_config(&cfg),
            Err(SettingsError::OutOfRange {
                key: "max_age_days".to_string(),
                min: 0.0,
                max: 365.0
            })
        );
    }

    #[test]
    fn ui_scale_is_85_to_125_percent() {
        for ok in [0.85, 1.0, 1.25] {
            let cfg = Config {
                ui_scale: ok,
                ..Default::default()
            };
            assert!(validate_config(&cfg).is_ok(), "{ok}");
        }
        for bad in [0.8, 1.3, f64::NAN] {
            let cfg = Config {
                ui_scale: bad,
                ..Default::default()
            };
            assert_eq!(
                validate_config(&cfg),
                Err(SettingsError::OutOfRange {
                    key: "ui_scale".to_string(),
                    min: 0.85,
                    max: 1.25
                }),
                "{bad}"
            );
        }
    }

    #[test]
    fn salary_bounds_and_target_rule() {
        let mut cfg = Config::default();
        // 0 = no limit; target == min is fine.
        cfg.salary.min = 2000.0;
        cfg.salary.target = 2000.0;
        cfg.salary.max = 0.0;
        assert!(validate_config(&cfg).is_ok());
        // Target below min is rejected.
        cfg.salary.target = 1500.0;
        assert_eq!(validate_config(&cfg), Err(SettingsError::SalaryTargetBelowMin));
        // Negative bounds are out of range — the interval check runs before
        // the target rule.
        cfg.salary.target = 3000.0;
        cfg.salary.min = -1.0;
        assert_eq!(
            validate_config(&cfg),
            Err(SettingsError::OutOfRange {
                key: "salary.min".to_string(),
                min: 0.0,
                max: f64::INFINITY
            })
        );
        cfg.salary.min = 0.0;
        cfg.salary.max = -5.0;
        assert_eq!(
            validate_config(&cfg),
            Err(SettingsError::OutOfRange {
                key: "salary.max".to_string(),
                min: 0.0,
                max: f64::INFINITY
            })
        );
    }

    #[test]
    fn portal_count_and_field_limits() {
        let mut cfg = Config {
            custom_sources: (0..MAX_PORTALS)
                .map(|i| source(&format!("p{i}"), &format!("Portal {i}"), None))
                .collect(),
            ..Default::default()
        };
        assert!(validate_config(&cfg).is_ok());
        cfg.custom_sources.push(source("p30", "Portal 30", None));
        assert_eq!(
            validate_config(&cfg),
            Err(SettingsError::TooMany {
                key: "custom_sources".to_string(),
                max: MAX_PORTALS
            })
        );
        cfg.custom_sources.pop();
        // Ids: lowercase alphanumerics, 1–12 characters.
        for bad in ["", "MyPortal", "abc def", "abcdefghijklm", "ė1"] {
            cfg.custom_sources[0].id = bad.to_string();
            assert_eq!(
                validate_config(&cfg),
                Err(SettingsError::BadSourceId {
                    index: 0,
                    id: bad.to_string()
                }),
                "id {bad:?} should be rejected"
            );
        }
        for good in ["a", "p1", "cvbankas2", "abcdefghijkl"] {
            cfg.custom_sources[0].id = good.to_string();
            assert!(validate_config(&cfg).is_ok(), "id {good:?} should pass");
        }
        // Names: ≤ 40 characters, counted as characters.
        cfg.custom_sources[0].id = "p1".to_string();
        cfg.custom_sources[0].name = "ė".repeat(MAX_SOURCE_NAME);
        assert!(validate_config(&cfg).is_ok());
        cfg.custom_sources[0].name = "ė".repeat(MAX_SOURCE_NAME + 1);
        assert_eq!(
            validate_config(&cfg),
            Err(SettingsError::TooLong {
                key: "custom_sources.name".to_string(),
                max: MAX_SOURCE_NAME
            })
        );
        // Patterns: ≤ 80 characters; `None` (auto-detected) is fine.
        cfg.custom_sources[0].name = "Portal".to_string();
        cfg.custom_sources[0].pattern = Some("/job/".to_string());
        assert!(validate_config(&cfg).is_ok());
        cfg.custom_sources[0].pattern = Some("x".repeat(MAX_SOURCE_PATTERN + 1));
        assert_eq!(
            validate_config(&cfg),
            Err(SettingsError::TooLong {
                key: "custom_sources.pattern".to_string(),
                max: MAX_SOURCE_PATTERN
            })
        );
        // The index points at the offending portal, not always the first.
        cfg.custom_sources[0].pattern = None;
        cfg.custom_sources[1].id = "Bad".to_string();
        assert_eq!(
            validate_config(&cfg),
            Err(SettingsError::BadSourceId {
                index: 1,
                id: "Bad".to_string()
            })
        );
    }

    #[test]
    fn error_codes_are_stable() {
        let cases = [
            (
                SettingsError::NotWhitelisted { key: "x".to_string() },
                "NOT_WHITELISTED",
            ),
            (SettingsError::NoRegions, "NO_REGIONS"),
            (
                SettingsError::TooMany {
                    key: "x".to_string(),
                    max: 1,
                },
                "TOO_MANY",
            ),
            (
                SettingsError::TooLong {
                    key: "x".to_string(),
                    max: 1,
                },
                "TOO_LONG",
            ),
            (
                SettingsError::OutOfRange {
                    key: "x".to_string(),
                    min: 0.0,
                    max: 1.0,
                },
                "OUT_OF_RANGE",
            ),
            (SettingsError::SalaryTargetBelowMin, "SALARY_TARGET_BELOW_MIN"),
            (
                SettingsError::BadSourceId {
                    index: 0,
                    id: "x".to_string(),
                },
                "BAD_SOURCE_ID",
            ),
        ];
        for (error, code) in cases {
            assert_eq!(error.code(), code);
        }
    }
}
