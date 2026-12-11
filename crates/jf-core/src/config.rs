//! Typed configuration model — the single source of truth for every setting
//! (spec §3.1, §4, §6, §8).
//!
//! Design (CLAUDE.md "Code"):
//!
//! - Defaults live **only** in the `Default` impls below. `config.json` stores
//!   user overrides and is deep-merged over `serde_json::to_value(Config::default())`
//!   before deserialisation (tasks 1.1.2–1.1.3), so every field is present in
//!   the value this struct is built from.
//! - Closed sets (interface language, regions, criteria, built-in sources) are
//!   enums, so an invalid stored value fails at deserialisation instead of
//!   reaching the logic.
//! - Open dictionaries (FX rates, per-host pauses, skill groups, red flags,
//!   detail caps) are `BTreeMap`s keyed by strings — they grow with user data,
//!   not with the code. `BTreeMap` keeps `config.json` output deterministic.
//! - Legacy keys (`delay_seconds`, `min_salary`) are accepted so legacy config
//!   files load; their mapping happens at load time (tasks 1.1.3, 1.1.5).
//! - Unknown keys are ignored, so a config written
//!   by a future version still loads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Interface language; only these three are accepted (spec §8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UiLang {
    /// English — the default and fallback language.
    #[default]
    En,
    /// Lithuanian.
    Lt,
    /// Russian.
    Ru,
}

/// Search region (spec §3.1): `lt` = Lithuania (any work format),
/// `eu` = remote, open to EU/Lithuania.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Region {
    /// Lithuania — all work formats.
    #[default]
    Lt,
    /// Europe — remote only.
    Eu,
}

/// A TOPSIS/AHP criterion (spec §6.5). The default order matches the default
/// `ahp_matrix` rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Criterion {
    /// CV fit (0–1, spec §6.2).
    Fit,
    /// Monthly gross salary in EUR (spec §6.3).
    Salary,
    /// Location / eligibility score (spec §6.4).
    Location,
}

/// The ten built-in job sources (spec §3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Site {
    /// LinkedIn guest search, Lithuania.
    Linkedin,
    /// cvbankas.lt.
    Cvbankas,
    /// cvonline.lt.
    Cvonline,
    /// cvmarket.lt.
    Cvmarket,
    /// cv.lt.
    Cvlt,
    /// LinkedIn guest search, "European Union" + Remote filter.
    #[serde(rename = "linkedin_eu")]
    LinkedinEu,
    /// Jobicy JSON API.
    Jobicy,
    /// Himalayas JSON API.
    Himalayas,
    /// Remote OK JSON feed.
    Remoteok,
    /// We Work Remotely RSS.
    Wwr,
}

impl Site {
    /// All built-in sources in the default order (spec §3.1).
    pub const ALL: [Site; 10] = [
        Site::Linkedin,
        Site::Cvbankas,
        Site::Cvonline,
        Site::Cvmarket,
        Site::Cvlt,
        Site::LinkedinEu,
        Site::Jobicy,
        Site::Himalayas,
        Site::Remoteok,
        Site::Wwr,
    ];

    /// The source key, as in `config.json` and job ids (`linkedin_eu`, …).
    pub fn key(self) -> &'static str {
        match self {
            Site::Linkedin => "linkedin",
            Site::Cvbankas => "cvbankas",
            Site::Cvonline => "cvonline",
            Site::Cvmarket => "cvmarket",
            Site::Cvlt => "cvlt",
            Site::LinkedinEu => "linkedin_eu",
            Site::Jobicy => "jobicy",
            Site::Himalayas => "himalayas",
            Site::Remoteok => "remoteok",
            Site::Wwr => "wwr",
        }
    }
}

/// A user's own job portal (spec §3.2). Limits, enforced by validation
/// (task 1.1.4): max 30 portals, name ≤40 chars, pattern ≤80 chars, id
/// lowercase alphanumerics ≤12 chars.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomSource {
    /// Stable id: lowercase alphanumerics, ≤12 chars.
    pub id: String,
    /// Display name (default: the portal's hostname).
    pub name: String,
    /// Search URL; `{kw}` marks where the search word goes. Without `{kw}`
    /// the page is fetched once.
    pub url: String,
    /// Optional link pattern (a URL substring such as `/job/`); `None` = the
    /// pattern is auto-detected from the listing page (spec §3.2).
    #[serde(default)]
    pub pattern: Option<String>,
    /// Which region the portal belongs to.
    pub region: Region,
    /// Whether the portal takes part in scans. New portals are added enabled
    /// (spec §3.2 "Test before add").
    pub enabled: bool,
}

/// Polite-fetching settings (spec §4). Any UI for these clamps to values at
/// least as polite as the defaults (CLAUDE.md "Product invariants").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RateConfig {
    /// Base pause between requests to the same host, in seconds (default 4 s).
    pub interval_seconds: f64,
    /// Per-host pauses in seconds, keyed by hostname (default: linkedin.com
    /// 12, remoteok.com 15, himalayas.app 6, jobicy.com 6).
    pub per_host: BTreeMap<String, f64>,
    /// Extra jitter added to each pause, as a fraction (default: up to +40 %),
    /// so requests never arrive in a burst.
    pub jitter: f64,
    /// Retries after HTTP 429/503/999 (default 2: wait 30 s, then 90 s).
    pub max_retries: u32,
    /// Cooldown length in hours when a host keeps failing or asks for more
    /// than 300 s (default 6 h); persisted in `cooldown.json`, survives
    /// restarts.
    pub cooldown_hours: f64,
}

/// Salary filter and scoring, €/month gross (spec §6.3, §8). `0` means "no
/// limit" for `min`/`max`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SalaryConfig {
    /// Hide jobs below this monthly gross salary (0 = no limit).
    pub min: f64,
    /// Monthly gross at/above which the salary score is 1.0 (default 3000).
    pub target: f64,
    /// Hide jobs above this monthly gross salary (0 = no limit).
    pub max: f64,
    /// Show jobs that state no salary (default: show, scored `unknown_score`).
    pub include_unknown: bool,
    /// Salary score given when no salary is stated (default 0.5).
    pub unknown_score: f64,
    /// "į rankas" (net) → gross conversion factor, LT 2026 approximation
    /// (default 1.65).
    pub net_to_gross: f64,
}

/// Weights of the fit components; they sum to 1 (spec §6.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FitWeights {
    /// Weight of the role component (title + URL slug words).
    pub role: f64,
    /// Weight of the skills component (group coverage + custom skills).
    pub skills: f64,
    /// Weight of the language component.
    pub language: f64,
    /// Weight of the seniority component.
    pub seniority: f64,
}

/// The user's matching profile — neutral until a CV is uploaded or Settings
/// are edited (spec §6.2, §7.3, §8).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileConfig {
    /// Target job titles, matched against job titles (filled from the CV).
    pub target_roles: Vec<String>,
    /// Words marking a managerial/lead role in titles (spec §6.2 role).
    pub role_words: Vec<String>,
    /// Domain words from CV job titles (support, delivery, data …).
    pub it_words: Vec<String>,
    /// Skill groups → member terms (from the CV or Settings). Replaces the
    /// default wholesale when merging (REPLACE_WHOLE).
    pub skill_groups: BTreeMap<String, Vec<String>>,
    /// How many matched skill groups count as 100 % skills coverage
    /// (default 4).
    pub skill_groups_for_full: u32,
    /// User-typed skills & abilities (phrases), max 60 (spec §8).
    pub custom_skills: Vec<String>,
    /// How many matched custom skills count as 100 % coverage (default 5).
    pub custom_skills_for_full: u32,
    /// Languages that give a bonus when the job requires them.
    pub language_bonus: Vec<String>,
    /// Languages that hurt fit when the job requires them.
    pub language_penalty: Vec<String>,
    /// Title words marking a good seniority level (spec §6.2 seniority).
    pub seniority_good: Vec<String>,
    /// Title words marking a lower seniority level.
    pub seniority_low: Vec<String>,
    /// Red-flag categories → title terms; each match subtracts
    /// `red_flag_penalty` unless the role matched 1.0 (spec §6.2). Replaces
    /// the default wholesale when merging (REPLACE_WHOLE).
    pub title_red_flags: BTreeMap<String, Vec<String>>,
    /// Fit component weights (sum = 1).
    pub fit_weights: FitWeights,
    /// Fit subtracted per matched red-flag category (default 0.4).
    pub red_flag_penalty: f64,
}

/// Smallest interface scale (85 %, spec §8).
pub const UI_SCALE_MIN: f64 = 0.85;
/// Largest interface scale (125 %, spec §8).
pub const UI_SCALE_MAX: f64 = 1.25;

/// The full application configuration (spec §3.1, §4, §6, §8).
///
/// `config.json` stores **only user overrides** and is written only when the
/// user saves something; the effective config is
/// `deep_merge(defaults, overrides)` deserialised into this struct (tasks
/// 1.1.2–1.1.3). Every field is therefore present after the merge, and the
/// struct requires all of them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    // ---- Search and sources (spec §3, §8) ----
    /// Search queries — filled from the CV; each query is a separate search
    /// on every site. Max 25, each ≤60 chars (spec §8).
    pub keywords: Vec<String>,
    /// English twins of Lithuanian queries (D34): LT query → EN query. LT
    /// sites search the LT query, EU boards and LinkedIn the twin. Set by
    /// applying a CV profile; replaces wholesale when merging.
    #[serde(default)]
    pub keyword_twins: BTreeMap<String, String>,
    /// Stop words applied to title + company + details + URL (spec §5.4).
    pub exclude: Vec<String>,
    /// Location stems for LT jobs (spec §6.4).
    pub locations: Vec<String>,
    /// Enabled built-in sources (spec §3.1); custom portals live in
    /// [`custom_sources`](Self::custom_sources).
    pub sites: Vec<Site>,
    /// Interface language (spec §8).
    pub ui_lang: UiLang,
    /// Interface scale, [`UI_SCALE_MIN`]–[`UI_SCALE_MAX`] (1.0 = 100 %, spec §8):
    /// the window's zoom, so text, tables and controls all grow or shrink.
    pub ui_scale: f64,
    /// Selected regions; at least one required (spec §8).
    pub regions: Vec<Region>,
    /// The user's own portals (spec §3.2), max 30.
    pub custom_sources: Vec<CustomSource>,
    /// LinkedIn location for the `lt` region (default "Lithuania").
    pub linkedin_location: String,
    /// LinkedIn location for the `eu` region (default "European Union").
    pub linkedin_eu_location: String,
    /// We Work Remotely RSS feeds (spec §3.1 `wwr`).
    pub wwr_feeds: Vec<String>,

    // ---- Eligibility, FX, paging and detail caps (spec §3–§6) ----
    /// Hide EU-remote jobs whose restrictions exclude Lithuania/EU instead
    /// of keeping them with a low score (spec §6.4).
    pub strict_eu_eligibility: bool,
    /// Approximate currency → EUR rates (spec §6.3); an unknown currency
    /// means "no salary".
    pub fx_to_eur: BTreeMap<String, f64>,
    /// Listing pages fetched per keyword (spec §4).
    pub pages_per_keyword: u32,
    /// Detail pages opened per scan in total (spec §4); the rest is queued
    /// for the next scan.
    pub max_details: u32,
    /// Per-site detail-page cap keyed by site key (spec §4). Replaces the
    /// default wholesale when merging (REPLACE_WHOLE).
    pub max_details_per_site: BTreeMap<String, u32>,
    /// A job counts as "new" when first seen within this many hours
    /// (spec §6.6).
    pub new_window_hours: u32,
    /// Skip job ads posted more than this many days ago: they are not opened,
    /// analysed or stored (spec §5). 0 = no limit. Ads without a date are kept.
    pub max_age_days: u32,

    // ---- Polite fetching (spec §4) ----
    /// Rate-limiter settings.
    pub rate: RateConfig,
    /// Group LinkedIn queries into OR-ed batches of N (0 = off, spec §3.1).
    pub linkedin_combine_keywords: u32,
    /// Stop paging when a listing page has only already-known jobs
    /// (spec §4).
    pub stop_paging_when_no_new: bool,

    // ---- Thresholds (spec §6.5, §8) ----
    /// Show jobs with TOPSIS score ≥ this (0–1, default 0.5).
    pub min_score: f64,
    /// Show jobs with CV fit ≥ this (0–1, default 0.4).
    pub min_fit: f64,

    // ---- Salary, criteria and ranking (spec §6.3, §6.5) ----
    /// Salary filter and scoring.
    pub salary: SalaryConfig,
    /// TOPSIS criteria; the order matches the [`ahp_matrix`](Self::ahp_matrix)
    /// rows.
    pub criteria: Vec<Criterion>,
    /// Saaty pairwise-comparison matrix for the criteria (default
    /// `[[1, 2, 4], [½, 1, 2], [¼, ½, 1]]` → weights 57.1 / 28.6 / 14.3 %).
    pub ahp_matrix: [[f64; 3]; 3],
    /// The matching profile.
    pub profile: ProfileConfig,

    // ---- Legacy keys (accepted; mapped at load time by `map_legacy_keys`) ----
    /// Legacy pause setting, superseded by `rate.interval_seconds` (spec §4):
    /// accepted but unused unless larger than the effective rate, so it can
    /// only make crawling more polite, never less.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delay_seconds: Option<f64>,
    /// Legacy flat salary floor: mapped to `salary.min` at load
    /// when the overrides contain no `salary` key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_salary: Option<f64>,
}

// ---------------------------------------------------------------------------
// Default tables (spec §3.1, §4, §6)
// ---------------------------------------------------------------------------

/// Default location stems for LT jobs (spec §6.4).
const DEF_LOCATIONS: [&str; 6] = ["nuotol", "remote", "hybrid", "hibrid", "lithuania", "lietuv"];

/// Default We Work Remotely feeds (spec §3.1 `wwr`).
const DEF_WWR_FEEDS: [&str; 3] = [
    "https://weworkremotely.com/categories/remote-management-and-finance-jobs.rss",
    "https://weworkremotely.com/categories/remote-customer-support-jobs.rss",
    "https://weworkremotely.com/categories/remote-product-jobs.rss",
];

/// Default role words (spec §6.2 role).
const DEF_ROLE_WORDS: [&str; 7] = ["manager", "lead", "head", "vadov", "director", "owner", "coordinator"];

/// Default language-penalty list (spec §6.2 language).
const DEF_LANGUAGE_PENALTY: [&str; 16] = [
    "german",
    "vokieciu",
    "french",
    "prancuzu",
    "italian",
    "spanish",
    "dutch",
    "finnish",
    "suomi",
    "latvian",
    "estonian",
    "japanese",
    "chinese",
    "turkish",
    "czech",
    "hungarian",
];

/// Default seniority "good" words (spec §6.2 seniority).
const DEF_SENIORITY_GOOD: [&str; 9] = [
    "manager",
    "lead",
    "head",
    "senior",
    "vadov",
    "director",
    "owner",
    "principal",
    "vyr",
];

/// Default seniority "low" words (spec §6.2 seniority). The duplicated
/// "specialist" entry is harmless.
const DEF_SENIORITY_LOW: [&str; 9] = [
    "specialist",
    "agent",
    "assistant",
    "operator",
    "konsultant",
    "specialist",
    "representative",
    "advisor",
    "trainee",
];

/// Terms of the default "developer role (coding)" red flag (spec §6.2).
const DEF_RED_FLAG_DEVELOPER: [&str; 11] = [
    "developer",
    "programuotoj",
    "software engineer",
    "devops engineer",
    "data engineer",
    "qa engineer",
    "tester",
    "frontend",
    "backend",
    "full stack",
    "architect",
];

/// Terms of the default "sales" red flag (spec §6.2).
const DEF_RED_FLAG_SALES: [&str; 4] = ["sales", "account executive", "pardavim", "business development"];

/// Clone a `&[&str]` default list into a `Vec<String>`.
fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|&w| w.to_string()).collect()
}

/// Default red-flag categories → terms (spec §6.2).
fn def_title_red_flags() -> BTreeMap<String, Vec<String>> {
    BTreeMap::from([
        ("developer role (coding)".to_string(), words(&DEF_RED_FLAG_DEVELOPER)),
        ("sales".to_string(), words(&DEF_RED_FLAG_SALES)),
    ])
}

impl Default for RateConfig {
    fn default() -> Self {
        Self {
            interval_seconds: 4.0,
            per_host: BTreeMap::from([
                ("linkedin.com".to_string(), 12.0),
                ("remoteok.com".to_string(), 15.0),
                ("himalayas.app".to_string(), 6.0),
                ("jobicy.com".to_string(), 6.0),
            ]),
            jitter: 0.4,
            max_retries: 2,
            cooldown_hours: 6.0,
        }
    }
}

impl Default for SalaryConfig {
    fn default() -> Self {
        Self {
            min: 0.0,
            target: 3000.0,
            max: 0.0,
            include_unknown: true,
            unknown_score: 0.5,
            net_to_gross: 1.65,
        }
    }
}

impl Default for FitWeights {
    fn default() -> Self {
        Self {
            role: 0.40,
            skills: 0.35,
            language: 0.10,
            seniority: 0.15,
        }
    }
}

impl Default for ProfileConfig {
    fn default() -> Self {
        Self {
            target_roles: Vec::new(),
            role_words: words(&DEF_ROLE_WORDS),
            it_words: Vec::new(),
            skill_groups: BTreeMap::new(),
            skill_groups_for_full: 4,
            custom_skills: Vec::new(),
            custom_skills_for_full: 5,
            language_bonus: Vec::new(),
            language_penalty: words(&DEF_LANGUAGE_PENALTY),
            seniority_good: words(&DEF_SENIORITY_GOOD),
            seniority_low: words(&DEF_SENIORITY_LOW),
            title_red_flags: def_title_red_flags(),
            fit_weights: FitWeights::default(),
            red_flag_penalty: 0.4,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            keywords: Vec::new(),
            keyword_twins: BTreeMap::new(),
            exclude: Vec::new(),
            locations: words(&DEF_LOCATIONS),
            sites: Site::ALL.to_vec(),
            ui_lang: UiLang::default(),
            ui_scale: 1.0,
            regions: vec![Region::default(), Region::Eu],
            custom_sources: Vec::new(),
            linkedin_location: "Lithuania".to_string(),
            linkedin_eu_location: "European Union".to_string(),
            wwr_feeds: words(&DEF_WWR_FEEDS),
            strict_eu_eligibility: true,
            fx_to_eur: BTreeMap::from([
                ("EUR".to_string(), 1.0),
                ("USD".to_string(), 0.86),
                ("GBP".to_string(), 1.15),
                ("CHF".to_string(), 1.07),
                ("PLN".to_string(), 0.235),
                ("SEK".to_string(), 0.09),
                ("NOK".to_string(), 0.085),
                ("DKK".to_string(), 0.134),
                ("CZK".to_string(), 0.04),
                ("CAD".to_string(), 0.62),
            ]),
            pages_per_keyword: 2,
            max_details: 40,
            max_details_per_site: BTreeMap::from([("linkedin".to_string(), 12), ("linkedin_eu".to_string(), 12)]),
            new_window_hours: 24,
            max_age_days: 30,
            rate: RateConfig::default(),
            linkedin_combine_keywords: 4,
            stop_paging_when_no_new: true,
            min_score: 0.5,
            min_fit: 0.4,
            salary: SalaryConfig::default(),
            criteria: vec![Criterion::Fit, Criterion::Salary, Criterion::Location],
            ahp_matrix: [[1.0, 2.0, 4.0], [0.5, 1.0, 2.0], [0.25, 0.5, 1.0]],
            profile: ProfileConfig::default(),
            delay_seconds: None,
            min_salary: None,
        }
    }
}

// ---------------------------------------------------------------------------
// Merging user overrides over the defaults (spec §8, task 1.1.2)
// ---------------------------------------------------------------------------

/// Dictionary keys whose override replaces the default map wholesale instead
/// of merging recursively (spec §8). Checked at
/// **every** depth, which is what replaces the nested `profile.skill_groups`
/// and `profile.title_red_flags` maps as well.
const REPLACE_WHOLE: &[&str] = &[
    "skill_groups",
    "title_red_flags",
    "max_details_per_site",
    "keyword_twins",
];

/// Deep-merge `overrides` over `defaults` (both JSON values).
///
/// Deep merge (spec §8: dictionary keys
/// `skill_groups`, `title_red_flags`, `max_details_per_site` "replace the
/// default instead of merging"):
///
/// - Two objects merge recursively, key by key — **except** for the
///   [`REPLACE_WHOLE`] keys, whose override value replaces the default map
///   entirely (setting one skill group does not keep the default groups).
/// - Arrays and scalars always replace: a user `keywords` list *is* the list,
///   not an addition to the default one.
/// - Type mismatches and keys missing from `defaults` take the override value.
/// - Keys only present in `defaults` survive.
/// - `overrides` of `null` counts as "no overrides"; any other non-object wins wholesale.
///
/// Neither input is mutated.
pub fn deep_merge(defaults: &Value, overrides: &Value) -> Value {
    if overrides.is_null() {
        return defaults.clone();
    }
    let (Value::Object(base), Value::Object(over)) = (defaults, overrides) else {
        return overrides.clone();
    };
    let mut out = base.clone();
    for (key, value) in over {
        out.insert(
            key.clone(),
            match (base.get(key), value) {
                (Some(base_child), over_child)
                    if !REPLACE_WHOLE.contains(&key.as_str())
                        && matches!(base_child, Value::Object(_))
                        && matches!(over_child, Value::Object(_)) =>
                {
                    deep_merge(base_child, over_child)
                }
                _ => value.clone(),
            },
        );
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    // Test panics are fine here; the workspace denies `unwrap`/`expect` in
    // library code only.
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use serde_json::json;

    #[test]
    fn default_config_round_trips_through_json() {
        let default = Config::default();
        let text = serde_json::to_string(&default).expect("defaults must serialise");
        let parsed: Config = serde_json::from_str(&text).expect("defaults must deserialise");
        assert_eq!(parsed, default);
    }

    #[test]
    fn defaults_match_the_spec_tables() {
        let d = Config::default();
        // Spec §8 / §3.1 closed sets and their defaults.
        assert_eq!(d.ui_lang, UiLang::En);
        assert!((d.ui_scale - 1.0).abs() < f64::EPSILON);
        assert_eq!(d.regions, vec![Region::Lt, Region::Eu]);
        assert_eq!(d.sites, Site::ALL.to_vec());
        assert_eq!(d.sites.len(), 10);
        for s in Site::ALL {
            assert_eq!(serde_json::to_value(s).unwrap(), serde_json::json!(s.key()));
        }
        assert_eq!(d.criteria, vec![Criterion::Fit, Criterion::Salary, Criterion::Location]);
        // Spec §4 polite-fetch defaults.
        assert_eq!(d.rate.interval_seconds, 4.0);
        assert_eq!(d.rate.per_host.get("linkedin.com"), Some(&12.0));
        assert_eq!(d.rate.per_host.get("remoteok.com"), Some(&15.0));
        assert_eq!(d.rate.jitter, 0.4);
        assert_eq!(d.rate.max_retries, 2);
        assert_eq!(d.rate.cooldown_hours, 6.0);
        assert_eq!(d.pages_per_keyword, 2);
        assert_eq!(d.max_details, 40);
        assert_eq!(d.max_details_per_site.get("linkedin"), Some(&12));
        assert_eq!(d.max_details_per_site.get("linkedin_eu"), Some(&12));
        assert!(d.stop_paging_when_no_new);
        // Spec §6.3 salary defaults and FX table.
        assert_eq!(d.salary.min, 0.0);
        assert_eq!(d.salary.target, 3000.0);
        assert_eq!(d.salary.max, 0.0);
        assert!(d.salary.include_unknown);
        assert_eq!(d.salary.unknown_score, 0.5);
        assert_eq!(d.salary.net_to_gross, 1.65);
        assert_eq!(d.fx_to_eur.get("EUR"), Some(&1.0));
        assert_eq!(d.fx_to_eur.get("USD"), Some(&0.86));
        assert_eq!(d.fx_to_eur.len(), 10);
        // Spec §6.5 thresholds and ranking constants.
        assert_eq!(d.min_score, 0.5);
        assert_eq!(d.min_fit, 0.4);
        assert_eq!(d.new_window_hours, 24);
        assert_eq!(d.max_age_days, 30);
        assert!(d.strict_eu_eligibility);
        assert_eq!(d.linkedin_location, "Lithuania");
        assert_eq!(d.linkedin_eu_location, "European Union");
        assert_eq!(d.linkedin_combine_keywords, 4);
        assert_eq!(d.wwr_feeds.len(), 3);
        assert_eq!(d.locations, words(&DEF_LOCATIONS));
        assert_eq!(d.ahp_matrix, [[1.0, 2.0, 4.0], [0.5, 1.0, 2.0], [0.25, 0.5, 1.0]]);
        // Spec §6.2 profile defaults.
        assert!(d.profile.target_roles.is_empty());
        assert!(d.profile.it_words.is_empty());
        assert!(d.profile.skill_groups.is_empty());
        assert_eq!(d.profile.skill_groups_for_full, 4);
        assert_eq!(d.profile.custom_skills_for_full, 5);
        assert_eq!(d.profile.role_words, words(&DEF_ROLE_WORDS));
        assert_eq!(d.profile.language_penalty, words(&DEF_LANGUAGE_PENALTY));
        assert_eq!(d.profile.seniority_good, words(&DEF_SENIORITY_GOOD));
        assert_eq!(d.profile.seniority_low, words(&DEF_SENIORITY_LOW));
        assert_eq!(d.profile.title_red_flags.len(), 2);
        assert_eq!(
            d.profile.title_red_flags.get("sales"),
            Some(&words(&DEF_RED_FLAG_SALES))
        );
        assert_eq!(d.profile.fit_weights.role, 0.40);
        assert_eq!(d.profile.fit_weights.skills, 0.35);
        assert_eq!(d.profile.fit_weights.language, 0.10);
        assert_eq!(d.profile.fit_weights.seniority, 0.15);
        assert_eq!(d.profile.red_flag_penalty, 0.4);
        // Legacy keys are absent by default.
        assert_eq!(d.delay_seconds, None);
        assert_eq!(d.min_salary, None);
    }

    #[test]
    fn enums_use_the_spec_key_strings() {
        // `linkedin_eu` is the one key that is not a single lowercase word.
        let value = serde_json::to_value(Site::LinkedinEu).expect("serialise");
        assert_eq!(value, json!("linkedin_eu"));
        let site: Site = serde_json::from_str("\"linkedin_eu\"").expect("deserialise");
        assert_eq!(site, Site::LinkedinEu);
        // Every built-in source round-trips through its stored key.
        for site in Site::ALL {
            let text = serde_json::to_string(&site).expect("serialise");
            let back: Site = serde_json::from_str(&text).expect("deserialise");
            assert_eq!(back, site);
        }
        let lang: UiLang = serde_json::from_str("\"lt\"").expect("deserialise");
        assert_eq!(lang, UiLang::Lt);
        let region: Region = serde_json::from_str("\"eu\"").expect("deserialise");
        assert_eq!(region, Region::Eu);
        let criterion: Criterion = serde_json::from_str("\"salary\"").expect("deserialise");
        assert_eq!(criterion, Criterion::Salary);
        // An unknown variant is a hard error, not a silent default.
        assert!(serde_json::from_str::<UiLang>("\"de\"").is_err());
    }

    #[test]
    fn custom_source_round_trips() {
        let source = CustomSource {
            id: "dba".to_string(),
            name: "DBA Jobs".to_string(),
            url: "https://jobs.example.com/search?q={kw}".to_string(),
            pattern: Some("/job/".to_string()),
            region: Region::Eu,
            enabled: true,
        };
        let text = serde_json::to_string(&source).expect("serialise");
        let back: CustomSource = serde_json::from_str(&text).expect("deserialise");
        assert_eq!(back, source);
        // A null (or missing) pattern means "auto-detect".
        let null_pattern: CustomSource =
            serde_json::from_str(r#"{"id":"x","name":"x","url":"u","pattern":null,"region":"lt","enabled":false}"#)
                .expect("deserialise");
        assert_eq!(null_pattern.pattern, None);
        assert!(!null_pattern.enabled);
        let missing_pattern: CustomSource =
            serde_json::from_str(r#"{"id":"x","name":"x","url":"u","region":"lt","enabled":true}"#)
                .expect("deserialise");
        assert_eq!(missing_pattern.pattern, None);
    }

    #[test]
    fn legacy_keys_are_accepted() {
        // Legacy configs may carry `delay_seconds` and `min_salary`; the struct
        // accepts them (their mapping happens at load time, tasks 1.1.3/1.1.5).
        let mut value = serde_json::to_value(Config::default()).expect("serialise");
        value["delay_seconds"] = json!(1.2);
        value["min_salary"] = json!(2000);
        let cfg: Config = serde_json::from_value(value).expect("deserialise");
        assert_eq!(cfg.delay_seconds, Some(1.2));
        assert_eq!(cfg.min_salary, Some(2000.0));
        // They are not part of the default JSON output.
        let default_value = serde_json::to_value(Config::default()).expect("serialise");
        assert!(default_value.get("delay_seconds").is_none());
        assert!(default_value.get("min_salary").is_none());
    }

    #[test]
    fn unknown_keys_are_ignored() {
        // A config written by a future version must still load.
        let mut value = serde_json::to_value(Config::default()).expect("serialise");
        value["some_future_key"] = json!(5);
        let cfg: Config = serde_json::from_value(value).expect("deserialise");
        assert_eq!(cfg, Config::default());
    }

    #[test]
    fn a_partial_override_object_fills_nested_defaults() {
        // This is the shape the overrides store produces after deep-merging
        // over the defaults (task 1.1.3): every key present, user values win.
        let mut value = serde_json::to_value(Config::default()).expect("serialise");
        value["min_score"] = json!(0.7);
        value["salary"]["target"] = json!(2500);
        value["rate"]["per_host"]["example.com"] = json!(20.0);
        let cfg: Config = serde_json::from_value(value).expect("deserialise");
        assert_eq!(cfg.min_score, 0.7);
        assert_eq!(cfg.salary.target, 2500.0);
        // Untouched sibling keys keep their defaults.
        assert_eq!(cfg.salary.min, 0.0);
        assert_eq!(cfg.rate.per_host.get("example.com"), Some(&20.0));
        assert_eq!(cfg.rate.per_host.get("linkedin.com"), Some(&12.0));
    }

    #[test]
    fn deep_merge_merges_nested_objects_and_keeps_default_keys() {
        let defaults = json!({"a": {"b": 1, "c": 2}, "top": "x"});
        let overrides = json!({"a": {"c": 3}});
        let merged = deep_merge(&defaults, &overrides);
        assert_eq!(
            merged,
            json!({"a": {"b": 1, "c": 3}, "top": "x"}),
            "untouched nested keys and top-level keys must survive"
        );
    }

    #[test]
    fn deep_merge_replaces_whole_for_the_replace_keys() {
        // Spec §8: skill_groups, title_red_flags, max_details_per_site replace
        // the default maps instead of merging — and the check happens at every
        // depth (the first two live under `profile` in the real config).
        let defaults = json!({
            "profile": {
                "skill_groups": {"backend": ["rust"], "frontend": ["js"]},
                "title_red_flags": {"sales": ["sales"]},
                "custom_skills": ["excel"],
            },
            "max_details_per_site": {"linkedin": 12, "linkedin_eu": 12},
        });
        let overrides = json!({
            "profile": {
                "skill_groups": {"backend": ["go"]},
                "title_red_flags": {"marketing": ["marketing"]},
            },
            "max_details_per_site": {"linkedin": 20},
        });
        let merged = deep_merge(&defaults, &overrides);
        assert_eq!(merged["profile"]["skill_groups"], json!({"backend": ["go"]}));
        assert_eq!(
            merged["profile"]["title_red_flags"],
            json!({"marketing": ["marketing"]})
        );
        assert_eq!(merged["max_details_per_site"], json!({"linkedin": 20}));
        // Sibling keys inside the same parent still merge normally.
        assert_eq!(merged["profile"]["custom_skills"], json!(["excel"]));
    }

    #[test]
    fn deep_merge_replaces_arrays_scalars_and_type_mismatches() {
        let defaults = json!({
            "keywords": ["a", "b"],
            "min_score": 0.5,
            "salary": {"min": 0.0, "target": 3000.0},
            "sites": ["cvbankas"],
        });
        let overrides = json!({
            "keywords": ["z"],         // arrays replace, never append
            "min_score": 0.7,          // scalars replace
            "salary": 1500.0,          // scalar over object replaces
            "sites": {"cvbankas": 1},  // object over array replaces
        });
        let merged = deep_merge(&defaults, &overrides);
        assert_eq!(merged["keywords"], json!(["z"]));
        assert_eq!(merged["min_score"], json!(0.7));
        assert_eq!(merged["salary"], json!(1500.0));
        assert_eq!(merged["sites"], json!({"cvbankas": 1}));
    }

    #[test]
    fn deep_merge_handles_null_and_non_object_overrides() {
        let defaults = json!({"a": 1});
        // Null overrides count as "no overrides" .
        assert_eq!(deep_merge(&defaults, &Value::Null), defaults);
        // Empty-object overrides leave the defaults untouched.
        assert_eq!(deep_merge(&defaults, &json!({})), defaults);
        // A non-object overrides wins wholesale; defaults need not be an object.
        assert_eq!(deep_merge(&defaults, &json!([1, 2])), json!([1, 2]));
        assert_eq!(deep_merge(&json!("scalar"), &json!({"a": 1})), json!({"a": 1}));
        // Neither input is mutated.
        assert_eq!(defaults, json!({"a": 1}));
    }

    #[test]
    fn deep_merge_over_the_defaults_yields_a_typed_config() {
        // The 1.1.1 + 1.1.2 (+ 1.1.3) pipeline: overrides merged over the
        // default JSON, then deserialised into the typed Config.
        let defaults_value = serde_json::to_value(Config::default()).expect("serialise");
        let overrides = json!({
            "rate": {"interval_seconds": 8.0, "per_host": {"cvbankas.lt": 20.0}},
            "profile": {"title_red_flags": {"support": ["helpdesk"]}},
            "min_fit": 0.6,
        });
        let merged = deep_merge(&defaults_value, &overrides);
        let cfg: Config = serde_json::from_value(merged).expect("deserialise");
        assert_eq!(cfg.rate.interval_seconds, 8.0);
        // per_host is NOT a replace-whole key: default hosts survive and the
        // user's host is added (spec §4 per-host pauses).
        assert_eq!(cfg.rate.per_host.get("cvbankas.lt"), Some(&20.0));
        assert_eq!(cfg.rate.per_host.get("linkedin.com"), Some(&12.0));
        // title_red_flags IS: the default categories are gone, only the
        // user's category remains.
        assert_eq!(
            cfg.profile.title_red_flags.get("support"),
            Some(&vec!["helpdesk".to_string()])
        );
        assert!(!cfg.profile.title_red_flags.contains_key("sales"));
        assert!(!cfg.profile.title_red_flags.contains_key("developer role (coding)"));
        assert_eq!(cfg.min_fit, 0.6);
        // Everything else keeps its default.
        assert_eq!(cfg.max_details_per_site.get("linkedin"), Some(&12));
        assert_eq!(cfg.ui_lang, UiLang::En);
    }
}
