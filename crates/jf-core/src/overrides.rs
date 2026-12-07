//! The user-overrides store (`config.json`) — spec §8/§12, plan task 1.1.3.
//!
//! `config.json` stores **only the user's overrides** (the old app wrote the
//! whole merged config; the new spec does not). The file is created only when
//! the user saves settings — a missing file means "no overrides". Overrides
//! become the effective settings through [`deep_merge`] over
//! [`Config::default`], with the REPLACE_WHOLE keys replacing wholesale.
//!
//! Purity note: this is the one jf-core module that touches the filesystem.
//! It uses plain `std::fs` against an explicit [`Path`] argument — no globals,
//! no clock, no I/O crates — so everything stays unit-testable on any OS.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde_json::{Map, Value};
use thiserror::Error;

use crate::config::{Config, deep_merge};

/// Why an overrides load / set / save / config call failed.
#[derive(Debug, Error)]
pub enum OverridesError {
    /// `config.json` could not be read.
    #[error("cannot read `{path}`: {source}")]
    Read {
        /// The overrides file path.
        path: String,
        /// The underlying I/O error.
        source: std::io::Error,
    },
    /// `config.json` could not be written.
    #[error("cannot write `{path}`: {source}")]
    Write {
        /// The overrides file path.
        path: String,
        /// The underlying I/O error.
        source: std::io::Error,
    },
    /// The file exists but is not valid JSON.
    #[error("config.json is not valid JSON: {source}")]
    Parse {
        /// The underlying parse error.
        source: serde_json::Error,
    },
    /// The top-level JSON value is not an object.
    #[error("config.json must contain a JSON object")]
    NotObject,
    /// A dotted path has an empty segment (`"a..b"`, `".a"`, `"a."`). Also the
    /// total fallback for the (unreachable) non-object intermediate case in
    /// [`Overrides::set`].
    #[error("bad config path `{path}`: empty segment")]
    BadPath {
        /// The offending dotted path.
        path: String,
    },
    /// A JSON value could not be serialized.
    #[error("config JSON could not be serialized: {source}")]
    Serialize {
        /// The underlying serialization error.
        source: serde_json::Error,
    },
    /// The merged overrides do not match the [`Config`] schema — e.g. a
    /// string where a number is expected.
    #[error("config.json does not match the config schema: {source}")]
    Invalid {
        /// The underlying deserialization error.
        source: serde_json::Error,
    },
}

/// The user's saved overrides — the contents of `config.json`.
///
/// Invariant: the inner value is always a JSON object, enforced by
/// [`Overrides::load`] and [`Overrides::from_value`].
#[derive(Debug, Clone, PartialEq)]
pub struct Overrides {
    /// The override map; always a JSON object.
    value: Map<String, Value>,
}

impl Default for Overrides {
    fn default() -> Self {
        Self { value: Map::new() }
    }
}

impl Overrides {
    /// Empty overrides — a fresh install or after a full reset.
    pub fn new() -> Self {
        Self::default()
    }

    /// Load overrides from `path`.
    ///
    /// A missing file means "no overrides" (the file is only created when the
    /// user saves). An empty or whitespace-only file counts as no overrides
    /// too. Anything else must parse as a JSON object.
    pub fn load(path: &Path) -> Result<Self, OverridesError> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Self::new()),
            Err(err) => {
                return Err(OverridesError::Read {
                    path: path.display().to_string(),
                    source: err,
                });
            }
        };
        if text.trim().is_empty() {
            return Ok(Self::new());
        }
        let value: Value = serde_json::from_str(&text).map_err(|source| OverridesError::Parse { source })?;
        Self::from_value(value)
    }

    /// Build overrides from an already-parsed JSON value; it must be an
    /// object.
    pub fn from_value(value: Value) -> Result<Self, OverridesError> {
        match value {
            Value::Object(map) => Ok(Self { value: map }),
            _ => Err(OverridesError::NotObject),
        }
    }

    /// Write the overrides as pretty-printed UTF-8 JSON (two-space indent,
    /// like the old app). Call **only** when the user saves — nothing else in
    /// the app writes the file.
    pub fn save(&self, path: &Path) -> Result<(), OverridesError> {
        let text = serde_json::to_string_pretty(&self.value).map_err(|source| OverridesError::Serialize { source })?;
        fs::write(path, text).map_err(|source| OverridesError::Write {
            path: path.display().to_string(),
            source,
        })
    }

    /// Look up a dotted path (e.g. `"salary.min"`) in the **raw overrides**;
    /// `None` when the user has not overridden it. Numeric segments index into
    /// arrays (`"keywords.0"`).
    pub fn get(&self, path: &str) -> Option<&Value> {
        let mut segments = path.split('.');
        let first = segments.next()?;
        let mut current = self.value.get(first)?;
        for segment in segments {
            current = match current {
                Value::Array(list) => list.get(segment.parse::<usize>().ok()?)?,
                value => value.get(segment)?,
            };
        }
        Some(current)
    }

    /// Set a dotted path in the overrides, creating intermediate objects as
    /// needed (the old app's `setdefault` walk). An intermediate that is not
    /// an object is replaced by a fresh one. Empty segments are a
    /// [`OverridesError::BadPath`].
    ///
    /// The value stored is the override itself: for the REPLACE_WHOLE keys
    /// (`skill_groups`, `title_red_flags`, `max_details_per_site`) the user's
    /// map replaces the defaults wholesale at merge time.
    pub fn set(&mut self, path: &str, value: Value) -> Result<(), OverridesError> {
        let segments: Vec<&str> = path.split('.').collect();
        if segments.iter().any(|segment| segment.is_empty()) {
            return Err(OverridesError::BadPath { path: path.to_string() });
        }
        let last = segments[segments.len() - 1];
        let parents = &segments[..segments.len() - 1];
        let mut current = &mut self.value;
        for segment in parents {
            let child = current
                .entry((*segment).to_string())
                .or_insert_with(|| Value::Object(Map::new()));
            if !child.is_object() {
                *child = Value::Object(Map::new());
            }
            // Unreachable while the invariant holds (the child was just
            // normalised to an object); `BadPath` is the total fallback.
            current = child
                .as_object_mut()
                .ok_or_else(|| OverridesError::BadPath { path: path.to_string() })?;
        }
        current.insert(last.to_string(), value);
        Ok(())
    }

    /// The effective settings as a JSON value: [`Config::default`] deep-merged
    /// with these overrides (spec §8), then the legacy keys mapped — the old
    /// app's `load_config` compatibility rules (task 1.1.5, see
    /// [`map_legacy_keys`]). This is what `--get` walks.
    pub fn merged(&self) -> Result<Value, OverridesError> {
        let defaults =
            serde_json::to_value(Config::default()).map_err(|source| OverridesError::Serialize { source })?;
        let mut merged = deep_merge(&defaults, &Value::Object(self.value.clone()));
        map_legacy_keys(&mut merged, &self.value);
        Ok(merged)
    }

    /// The effective typed [`Config`]: defaults deep-merged with the
    /// overrides, then deserialized. Schema violations (e.g. `"0.7"` where a
    /// number is expected) surface as [`OverridesError::Invalid`].
    pub fn config(&self) -> Result<Config, OverridesError> {
        let merged = self.merged()?;
        serde_json::from_value(merged).map_err(|source| OverridesError::Invalid { source })
    }
}

/// Parse the value part of a `--set path=value` CLI argument (spec §12, task
/// 1.1.6): **JSON first, else the raw string** — the old app's `cfg_set`
/// (`json.loads(raw)`, `ValueError` → `raw`). The caller splits `path=value`
/// on the first `=` (the clap CLI, task 8.1).
///
/// `"3000"` → number, `"true"` → bool, `"[\"a\"]"` → array,
/// `"{\"min\": 100}"` → object, `"\"quoted\""` → the string `quoted` (a
/// JSON string loses its quotes), and anything unparseable (`linkedin`,
/// `1.2.3`, `""`) → string. Strict JSON throughout: `NaN`/`Infinity` —
/// which Python's `json` accepted — fall back to strings here. `"null"` →
/// JSON null, stored as-is: deep-merge keeps a nested null at its path (the
/// old app's `None` replaced too), so the typed config rejects it like any
/// other schema violation — there is no reset-to-default semantics.
pub fn parse_set_value(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_owned()))
}

/// Apply the old app's `load_config` compatibility mappings to the merged
/// settings in place (spec §4/§8, task 1.1.5). `overrides` is the raw user
/// map:
///
/// - `min_salary` (the v1/v2 flat salary floor) → `salary.min`, but only
///   when the overrides hold **no** `salary` key at all — a partial or
///   `null` `salary` override counts as present, mirroring the old
///   `"salary" not in user`. The old app also required a truthy value;
///   `0` maps onto the default floor anyway, so "is a number" suffices.
/// - `delay_seconds` (the legacy base pause) → `rate.interval_seconds`, but
///   only when **larger** than the effective rate: the polite-crawling
///   invariant never lets a setting lower the pause, so the legacy value can
///   only raise it. Compared against the merged rate, not the default — a
///   user override of `rate.interval_seconds` participates in the `max`.
fn map_legacy_keys(merged: &mut Value, overrides: &Map<String, Value>) {
    if !overrides.contains_key("salary") {
        if let Some(floor) = overrides.get("min_salary").and_then(Value::as_f64) {
            if let Some(min) = merged.get_mut("salary").and_then(|salary| salary.get_mut("min")) {
                *min = Value::from(floor);
            }
        }
    }
    if let Some(delay) = overrides.get("delay_seconds").and_then(Value::as_f64) {
        if let Some(interval) = merged.get_mut("rate").and_then(|rate| rate.get_mut("interval_seconds")) {
            if interval.as_f64().is_some_and(|current| delay > current) {
                *interval = Value::from(delay);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::settings::{SettingsError, validate_config};
    use serde_json::json;
    use tempfile::TempDir;

    /// Path of `config.json` inside a fresh temp dir.
    fn config_path(dir: &TempDir) -> std::path::PathBuf {
        dir.path().join("config.json")
    }

    #[test]
    fn missing_file_means_no_overrides() {
        let dir = TempDir::new().unwrap();
        let path = config_path(&dir);
        let overrides = Overrides::load(&path).unwrap();
        assert_eq!(overrides, Overrides::new());
        assert_eq!(overrides.get("salary.min"), None);
        assert_eq!(overrides.config().unwrap(), Config::default());
    }

    #[test]
    fn load_reads_overrides_and_get_walks_dotted_paths() {
        let dir = TempDir::new().unwrap();
        let path = config_path(&dir);
        fs::write(&path, r#"{"salary": {"min": 1500}, "keywords": ["rust", "erp"]}"#).unwrap();
        let overrides = Overrides::load(&path).unwrap();
        assert_eq!(overrides.get("salary.min"), Some(&json!(1500)));
        assert_eq!(overrides.get("keywords.1"), Some(&json!("erp")));
        assert_eq!(overrides.get("salary.max"), None);
        assert_eq!(overrides.get("nope.nope"), None);
        // The stored override beats the default; untouched keys keep theirs.
        let config = overrides.config().unwrap();
        assert_eq!(config.salary.min, 1500.0);
        assert_eq!(config.salary.target, 3000.0);
        assert_eq!(config.keywords, vec!["rust".to_string(), "erp".to_string()]);
    }

    #[test]
    fn set_creates_intermediates_replaces_scalars_and_rejects_empty_segments() {
        let mut overrides = Overrides::new();
        overrides.set("salary.min", json!(2000)).unwrap();
        overrides.set("salary.target", json!(3500)).unwrap();
        overrides.set("rate.per_host.cvbankas.lt", json!(20)).unwrap();
        assert_eq!(overrides.get("salary.min"), Some(&json!(2000)));
        assert_eq!(overrides.get("salary.target"), Some(&json!(3500)));
        assert_eq!(overrides.get("rate.per_host.cvbankas.lt"), Some(&json!(20)));
        // A scalar in the way is replaced by a fresh object.
        overrides.set("salary", json!(5)).unwrap();
        assert_eq!(overrides.get("salary"), Some(&json!(5)));
        overrides.set("salary.min", json!(9)).unwrap();
        assert_eq!(overrides.get("salary.min"), Some(&json!(9)));
        // Empty segments are rejected; `get` stays forgiving.
        assert!(matches!(
            overrides.set("a..b", json!(1)),
            Err(OverridesError::BadPath { .. })
        ));
        assert!(matches!(
            overrides.set(".x", json!(1)),
            Err(OverridesError::BadPath { .. })
        ));
        assert!(matches!(
            overrides.set("x.", json!(1)),
            Err(OverridesError::BadPath { .. })
        ));
        assert_eq!(overrides.get("a..b"), None);
    }

    #[test]
    fn save_writes_only_overrides_as_pretty_utf8_and_round_trips() {
        let dir = TempDir::new().unwrap();
        let path = config_path(&dir);
        let mut overrides = Overrides::new();
        overrides.set("salary.min", json!(1500)).unwrap();
        overrides.save(&path).unwrap();
        // Pretty-printed with a two-space indent, exactly.
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "{\n  \"salary\": {\n    \"min\": 1500\n  }\n}"
        );
        // More keys, including non-ASCII.
        overrides.set("keywords", json!(["dviratininkas"])).unwrap();
        overrides.set("profile.custom_skills", json!(["Jūra ėjimas"])).unwrap();
        overrides.save(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("Jūra ėjimas")); // UTF-8, not \u-escaped
        assert!(!text.contains("\\u"));
        // Only overrides are written — defaults stay out of the file (the
        // change from the old app, which saved the merged config).
        assert!(!text.contains("ui_lang"));
        assert!(!text.contains("ahp_matrix"));
        // Round-trip: reloading yields the same overrides.
        assert_eq!(Overrides::load(&path).unwrap(), overrides);
    }

    #[test]
    fn file_is_written_only_on_save() {
        let dir = TempDir::new().unwrap();
        let path = config_path(&dir);
        let mut overrides = Overrides::load(&path).unwrap();
        overrides.set("min_score", json!(0.7)).unwrap();
        assert!(!path.exists()); // `set` alone writes nothing
        overrides.save(&path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "{\n  \"min_score\": 0.7\n}");
        overrides.set("min_score", json!(0.8)).unwrap();
        assert_eq!(
            // still the old file until saved again
            fs::read_to_string(&path).unwrap(),
            "{\n  \"min_score\": 0.7\n}"
        );
        overrides.save(&path).unwrap();
        assert_eq!(Overrides::load(&path).unwrap(), overrides);
    }

    #[test]
    fn malformed_and_empty_files() {
        let dir = TempDir::new().unwrap();
        let path = config_path(&dir);
        fs::write(&path, "{oops").unwrap();
        assert!(matches!(Overrides::load(&path), Err(OverridesError::Parse { .. })));
        fs::write(&path, "[1, 2]").unwrap();
        assert!(matches!(Overrides::load(&path), Err(OverridesError::NotObject)));
        fs::write(&path, "").unwrap();
        assert_eq!(Overrides::load(&path).unwrap(), Overrides::new());
        fs::write(&path, "  \n ").unwrap();
        assert_eq!(Overrides::load(&path).unwrap(), Overrides::new());
    }

    #[test]
    fn merged_and_config_apply_overrides_over_defaults() {
        let mut overrides = Overrides::new();
        overrides.set("min_score", json!(0.7)).unwrap();
        overrides
            .set("profile.title_red_flags", json!({"support": ["helpdesk"]}))
            .unwrap();
        let merged = overrides.merged().unwrap();
        assert_eq!(merged.get("min_score"), Some(&json!(0.7)));
        // Defaults-only keys survive the merge.
        assert_eq!(
            merged.get("max_details_per_site").unwrap().get("linkedin"),
            Some(&json!(12))
        );
        // REPLACE_WHOLE: the user's map replaces the defaults wholesale.
        assert_eq!(
            merged.get("profile").unwrap().get("title_red_flags"),
            Some(&json!({"support": ["helpdesk"]}))
        );
        let config = overrides.config().unwrap();
        assert_eq!(config.min_score, 0.7);
        assert!(!config.profile.title_red_flags.contains_key("sales"));
        assert_eq!(config.max_details_per_site.get("linkedin"), Some(&12));
    }

    #[test]
    fn schema_violation_surfaces_as_invalid() {
        let dir = TempDir::new().unwrap();
        let path = config_path(&dir);
        fs::write(&path, r#"{"min_score": "maybe"}"#).unwrap();
        let overrides = Overrides::load(&path).unwrap();
        assert!(matches!(overrides.config(), Err(OverridesError::Invalid { .. })));
        // `merged` still works — it does not type-check.
        assert_eq!(overrides.merged().unwrap().get("min_score"), Some(&json!("maybe")));
    }

    #[test]
    fn legacy_min_salary_maps_to_salary_min_only_without_salary_override() {
        // v1/v2 flat floor → salary.min (old app: `user.get("min_salary")
        // and "salary" not in user`).
        let mut overrides = Overrides::new();
        overrides.set("min_salary", json!(2000)).unwrap();
        let config = overrides.config().unwrap();
        assert_eq!(config.salary.min, 2000.0);
        assert_eq!(config.salary.target, 3000.0); // untouched default
        assert_eq!(
            overrides.merged().unwrap().get("salary").unwrap().get("min"),
            // The mapped value is f64-backed (`2000.0`), unlike `json!(2000)`'s
            // integer form — `PartialEq` tells them apart, so parse through
            // `json!`.
            Some(&json!(serde_json::from_str::<Value>("2000.0").unwrap()))
        );
        // A `salary` key in the overrides — even partial, even null — counts
        // as present: the floor is not mapped.
        let mut partial = Overrides::new();
        partial.set("min_salary", json!(2000)).unwrap();
        partial.set("salary", json!({"target": 4000})).unwrap();
        let config = partial.config().unwrap();
        assert_eq!(config.salary.min, 0.0);
        assert_eq!(config.salary.target, 4000.0);
        let mut null_salary = Overrides::new();
        null_salary.set("min_salary", json!(2000)).unwrap();
        null_salary.set("salary", json!(null)).unwrap();
        // `salary: null` counts as present for the rule — and deep-merge
        // takes an explicit null as a value (old-app semantics), so the
        // typed config surfaces the null as a schema violation instead of a
        // mapped floor.
        assert!(matches!(null_salary.config(), Err(OverridesError::Invalid { .. })));
        // The mapped floor feeds validation: 4000 over the default target
        // 3000 → the user must raise the target (spec §8).
        let mut high = Overrides::new();
        high.set("min_salary", json!(4000)).unwrap();
        assert_eq!(
            validate_config(&high.config().unwrap()),
            Err(SettingsError::SalaryTargetBelowMin)
        );
    }

    #[test]
    fn legacy_delay_seconds_raises_the_interval_only_when_larger() {
        // Larger than the effective rate → mapped (politeness: never lower).
        let mut slower = Overrides::new();
        slower.set("delay_seconds", json!(10)).unwrap();
        assert_eq!(slower.config().unwrap().rate.interval_seconds, 10.0);
        assert_eq!(
            slower.merged().unwrap().get("rate").unwrap().get("interval_seconds"),
            Some(&json!(serde_json::from_str::<Value>("10.0").unwrap())) // f64-backed, see above
        );
        // Smaller — e.g. the old app's own 1.2 default — stays unused.
        let mut faster = Overrides::new();
        faster.set("delay_seconds", json!(1.2)).unwrap();
        assert_eq!(faster.config().unwrap().rate.interval_seconds, 4.0);
        // Compared against the effective rate, not the default: a user
        // override of 8 s wins over a legacy 2 s, and loses to 10 s.
        let mut mixed = Overrides::new();
        mixed.set("delay_seconds", json!(2)).unwrap();
        mixed.set("rate.interval_seconds", json!(8)).unwrap();
        assert_eq!(mixed.config().unwrap().rate.interval_seconds, 8.0);
        mixed.set("delay_seconds", json!(10)).unwrap();
        assert_eq!(mixed.config().unwrap().rate.interval_seconds, 10.0);
        // The legacy keys stay readable on the typed config.
        assert_eq!(slower.config().unwrap().delay_seconds, Some(10.0));
    }

    #[test]
    fn parse_set_value_is_json_first_else_string() {
        // JSON first (old app's cfg_set: `json.loads(raw)` except → raw).
        assert_eq!(parse_set_value("3000"), json!(3000));
        assert_eq!(parse_set_value("1.5"), json!(1.5));
        assert_eq!(parse_set_value("true"), json!(true));
        assert_eq!(parse_set_value("false"), json!(false));
        assert_eq!(parse_set_value("null"), Value::Null);
        assert_eq!(parse_set_value("[1, 2]"), json!([1, 2]));
        assert_eq!(parse_set_value("{\"min\": 100}"), json!({"min": 100}));
        // A JSON string loses its quotes; bare text stays a string.
        assert_eq!(parse_set_value("\"quoted\""), json!("quoted"));
        assert_eq!(parse_set_value("linkedin"), json!("linkedin"));
        // Unparseable → the raw string, verbatim.
        assert_eq!(parse_set_value("1.2.3"), json!("1.2.3"));
        assert_eq!(parse_set_value(""), json!(""));
        assert_eq!(parse_set_value("  "), json!("  "));
        // Strict JSON: NaN/Infinity (Python-isms) are strings here.
        assert_eq!(parse_set_value("NaN"), json!("NaN"));
        // Surrounding whitespace is fine for both parsers.
        assert_eq!(parse_set_value(" 3000 "), json!(3000));
    }

    #[test]
    fn parse_set_value_feeds_the_store() {
        let mut overrides = Overrides::new();
        overrides.set("salary.min", parse_set_value("2500")).unwrap();
        assert_eq!(overrides.config().unwrap().salary.min, 2500.0);
        overrides.set("keywords", parse_set_value("[\"a\", \"b\"]")).unwrap();
        assert_eq!(
            overrides.config().unwrap().keywords,
            vec!["a".to_string(), "b".to_string()]
        );
        // A null value is stored as-is (old deep-merge: None replaced), so
        // the typed config surfaces it as a schema violation — no reset.
        overrides.set("salary.min", parse_set_value("null")).unwrap();
        assert!(matches!(overrides.config(), Err(OverridesError::Invalid { .. })));
    }
}
