//! The profile patch built from a parsed CV (spec §7.3), its state file
//! `cv_profile.json`, and applying / restoring it (spec §7.4).
//!
//! The patch is a set of `config.json` overrides keyed by dotted path
//! (`keywords`, `profile.skill_groups`, …). Applying saves the current
//! `config.json` to `config.backup.json` first; restoring puts it back.

use crate::data::{
    CITIES, GENERIC_TITLE_WORDS, LANGUAGES, NORDIC_BONUS, PENALTY_KEYS, PENALTY_POOL, ROLE_NOUNS_EN, SKIP_WORDS,
    SOFTWARE_GROUP, TAXONOMY,
};
use crate::parse::{CvProfile, reduce_title};
use jf_core::config::Config;
use jf_core::overrides::{Overrides, OverridesError};
use jf_core::settings::{MAX_KEYWORD_LEN, MAX_KEYWORDS};
use jf_core::text::{has_term_cv, norm};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

/// Most target roles (spec §7.3).
pub const MAX_TARGET_ROLES: usize = 20;
/// Most domain words (spec §7.3).
pub const MAX_IT_WORDS: usize = 15;
/// Most skills pre-filled into "My skills & abilities" (spec §7.4).
pub const MAX_PREFILL_SKILLS: usize = 30;
/// Red-flag category removed for developer CVs (spec §6.2 default key).
pub const FLAG_DEVELOPER: &str = "developer role (coding)";
/// Red-flag category removed for sales CVs.
pub const FLAG_SALES: &str = "sales";
/// Software skills that make a CV a developer CV (spec §7.3).
const DEVELOPER_SKILLS: usize = 4;
/// Title words of a developer CV (spec §7.3).
const DEVELOPER_TITLE_WORDS: &[&str] = &[
    "developer",
    "engineer",
    "architect",
    "programuotoj",
    "inzinier",
    "architekt",
];
/// Title words of a sales CV (spec §7.3).
const SALES_TITLE_WORDS: &[&str] = &["sales", "account", "business development", "pardavim"];
/// Stop words added for senior profiles (spec §7.3).
const SENIOR_EXCLUDE: &[&str] = &["junior", "jaunesn", "internship", "praktik"];
/// Seniority words for a senior profile: (good, low) (spec §7.3).
const SENIOR_WORDS: (&[&str], &[&str]) = (
    &[
        "manager",
        "lead",
        "head",
        "senior",
        "vadov",
        "director",
        "owner",
        "principal",
        "vyr",
    ],
    &[
        "specialist",
        "agent",
        "assistant",
        "operator",
        "konsultant",
        "representative",
        "advisor",
        "trainee",
    ],
);
/// Seniority words for a non-senior profile: (good, low) (spec §7.3).
const JUNIOR_WORDS: (&[&str], &[&str]) = (
    &[
        "junior",
        "jaunesn",
        "specialist",
        "assistant",
        "trainee",
        "associate",
        "analyst",
    ],
    &["head of", "director", "chief", "principal"],
);

/// The user's edits on the review screen (spec §7.4).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ApplyEdits {
    /// Search queries as edited.
    pub queries: Vec<String>,
    /// Ticked skill groups.
    pub groups: Vec<String>,
    /// "My skills & abilities".
    pub custom_skills: Vec<String>,
}

/// `config.json` overrides keyed by dotted path.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ProfilePatch(pub BTreeMap<String, Value>);

/// Strings as a JSON array.
fn arr<S: AsRef<str>>(items: &[S]) -> Value {
    Value::Array(items.iter().map(|s| Value::String(s.as_ref().to_string())).collect())
}

/// Push `s` unless empty or already present.
fn push_unique(list: &mut Vec<String>, s: &str) {
    let s = s.trim();
    if !s.is_empty() && !list.iter().any(|x| x == s) {
        list.push(s.to_string());
    }
}

/// Queries cleaned like the Settings field: trimmed, ≤ 60 chars, no
/// duplicates, ≤ 25.
fn clean_queries(qs: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for q in qs {
        let q: String = q.trim().chars().take(MAX_KEYWORD_LEN).collect();
        push_unique(&mut out, &q);
    }
    out.truncate(MAX_KEYWORDS);
    out
}

/// `clamp(round(n · 0.6), lo, 4)` (spec §7.3/§7.4).
fn groups_for_full(n: usize, lo: u32) -> u32 {
    let v = (n as f64 * 0.6).round();
    let v = if v.is_finite() && v > 0.0 {
        v.min(f64::from(u32::MAX)) as u32
    } else {
        0
    };
    v.clamp(lo, 4)
}

/// The user's languages at a working level (basic ones do not count, D41).
fn working_languages(cv: &CvProfile) -> Vec<&str> {
    cv.languages
        .iter()
        .filter(|l| !cv.basic_languages.contains(l))
        .map(String::as_str)
        .collect()
}

/// Domain words (spec §7.3): "it" + title words that are not role nouns,
/// skip words or generic words; ≤ 15.
pub fn it_words(titles: &[String]) -> Vec<String> {
    let mut out = vec!["it".to_string()];
    for t in titles {
        for w in norm(t).split(|c: char| !c.is_alphanumeric()) {
            let generic = w.chars().count() < 2
                || ROLE_NOUNS_EN.contains(&w)
                || GENERIC_TITLE_WORDS.contains(&w)
                || SKIP_WORDS.iter().any(|s| {
                    if s.chars().count() >= 5 {
                        w.starts_with(s)
                    } else {
                        w == *s
                    }
                })
                || crate::data::ROLE_STEMS_LT.iter().any(|s| w.starts_with(s));
            if !generic {
                push_unique(&mut out, w);
            }
        }
    }
    out.truncate(MAX_IT_WORDS);
    out
}

/// Build the patch (spec §7.3). With `edits`, the user's queries, ticked
/// groups and skills are used and groups-for-full may go down to 1 (§7.4).
pub fn build_profile_patch(cv: &CvProfile, current: &Config, edits: Option<&ApplyEdits>) -> ProfilePatch {
    let mut p = BTreeMap::new();
    let queries = clean_queries(edits.map_or(&cv.queries, |e| &e.queries));
    let twins: BTreeMap<String, String> = cv
        .query_twins
        .iter()
        .filter(|(lt, _)| queries.contains(lt))
        .cloned()
        .collect();
    p.insert("keywords".into(), arr(&queries));
    p.insert("keyword_twins".into(), json!(twins));

    // Target roles: queries + twins + normalised titles + their reduced forms.
    let mut roles = Vec::new();
    for q in &queries {
        push_unique(&mut roles, q);
    }
    for en in twins.values() {
        push_unique(&mut roles, en);
    }
    for t in &cv.titles {
        push_unique(&mut roles, &t.to_lowercase());
        push_unique(&mut roles, &reduce_title(t));
    }
    roles.truncate(MAX_TARGET_ROLES);
    p.insert("profile.target_roles".into(), arr(&roles));

    // Skill groups with full taxonomy terms.
    let groups: Vec<&str> = match edits {
        Some(e) => cv
            .skills
            .iter()
            .map(|h| h.group.as_str())
            .filter(|g| e.groups.iter().any(|x| x == g))
            .collect(),
        None => cv.skills.iter().map(|h| h.group.as_str()).collect(),
    };
    let skill_groups: BTreeMap<&str, Vec<&str>> = groups
        .iter()
        .filter_map(|g| {
            TAXONOMY
                .iter()
                .find(|(t, _)| t == g)
                .map(|(t, terms)| (*t, terms.to_vec()))
        })
        .collect();
    p.insert("profile.skill_groups".into(), json!(skill_groups));
    p.insert(
        "profile.skill_groups_for_full".into(),
        json!(groups_for_full(groups.len(), if edits.is_some() { 1 } else { 2 })),
    );

    // My skills & abilities: the edits, else CV terms if the user has none.
    if let Some(e) = edits {
        p.insert("profile.custom_skills".into(), arr(&clean_queries(&e.custom_skills)));
    } else if current.profile.custom_skills.is_empty() {
        let mut terms = Vec::new();
        for h in &cv.skills {
            for t in &h.terms {
                push_unique(&mut terms, t);
            }
        }
        terms.truncate(MAX_PREFILL_SKILLS);
        p.insert("profile.custom_skills".into(), arr(&terms));
    }

    p.insert("profile.it_words".into(), arr(&it_words(&cv.titles)));

    // Red flags.
    let titles = cv.titles.join(" | ");
    let software = cv
        .skills
        .iter()
        .find(|h| h.group == SOFTWARE_GROUP)
        .map_or(0, |h| h.terms.len());
    let developer = software >= DEVELOPER_SKILLS || DEVELOPER_TITLE_WORDS.iter().any(|w| has_term_cv(w, &titles));
    let sales = SALES_TITLE_WORDS.iter().any(|w| has_term_cv(w, &titles));
    let mut flags = current.profile.title_red_flags.clone();
    if developer {
        flags.remove(FLAG_DEVELOPER);
    }
    if sales {
        flags.remove(FLAG_SALES);
    }
    p.insert("profile.title_red_flags".into(), json!(flags));

    // Seniority words.
    let (good, low) = if cv.senior { SENIOR_WORDS } else { JUNIOR_WORDS };
    p.insert("profile.seniority_good".into(), arr(good));
    p.insert("profile.seniority_low".into(), arr(low));

    // Languages.
    let known = working_languages(cv);
    let knows_nordic = LANGUAGES.iter().any(|(k, _, nordic, _)| *nordic && known.contains(k));
    let mut bonus = Vec::new();
    for (key, stems, _, common) in LANGUAGES {
        if !common && known.contains(key) {
            for s in *stems {
                push_unique(&mut bonus, s);
            }
        }
    }
    if knows_nordic {
        for s in NORDIC_BONUS {
            push_unique(&mut bonus, s);
        }
    }
    let penalty: Vec<&str> = PENALTY_POOL
        .iter()
        .copied()
        .filter(|stem| {
            let Some((_, key)) = PENALTY_KEYS.iter().find(|(s, _)| s == stem) else {
                return true;
            };
            let nordic = LANGUAGES.iter().any(|(k, _, n, _)| k == key && *n);
            !(known.contains(key) || nordic && knows_nordic)
        })
        .collect();
    p.insert("profile.language_bonus".into(), arr(&bonus));
    p.insert("profile.language_penalty".into(), arr(&penalty));

    // Locations: the CV city's stems + the defaults.
    let mut locations = Vec::new();
    if let Some((_, stems)) = cv.city.as_deref().and_then(|c| CITIES.iter().find(|(n, _)| *n == c)) {
        for s in *stems {
            push_unique(&mut locations, s);
        }
    }
    for s in Config::default().locations {
        push_unique(&mut locations, &s);
    }
    p.insert("locations".into(), arr(&locations));

    // Stop words for senior profiles, on top of the user's own.
    if cv.senior {
        let mut exclude = current.exclude.clone();
        for s in SENIOR_EXCLUDE {
            push_unique(&mut exclude, s);
        }
        p.insert("exclude".into(), arr(&exclude));
    }
    ProfilePatch(p)
}

/// The `cv_profile.json` contents (spec §2.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CvState {
    /// Uploaded file name, as the user had it.
    pub file_name: String,
    /// Upload time (ISO-8601, from the caller's clock).
    pub uploaded_at: String,
    /// What the CV says.
    pub profile: CvProfile,
    /// The suggested patch.
    pub patch: ProfilePatch,
    /// Whether a patch from this CV is applied.
    pub applied: bool,
    /// When it was applied.
    pub applied_at: Option<String>,
}

/// Errors of the profile files. `code()` gives the UI code.
#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    /// Reading or writing a file failed.
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    /// A JSON file is broken.
    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// The settings file could not be used.
    #[error(transparent)]
    Config(#[from] OverridesError),
    /// "Restore" without a backup.
    #[error("there is no previous profile to restore")]
    NoBackup,
}

impl ProfileError {
    /// Stable error code for the UI.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io(_) | Self::Json(_) => "CV_PROFILE_ERROR",
            Self::Config(_) => "CONFIG_ERROR",
            Self::NoBackup => "NO_BACKUP",
        }
    }
}

/// Write `text` to `path` via a temporary file and a rename.
fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)
}

/// Save `cv_profile.json` (pretty JSON).
pub fn save_state(path: &Path, state: &CvState) -> Result<(), ProfileError> {
    write_atomic(path, &serde_json::to_string_pretty(state)?)?;
    Ok(())
}

/// Load `cv_profile.json`; `None` if there is none.
pub fn load_state(path: &Path) -> Result<Option<CvState>, ProfileError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(serde_json::from_str(&text)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Apply a patch (spec §7.4): back up `config.json` to `backup` (an empty
/// object if there is no config; an existing backup is kept so "Restore"
/// returns to the settings from before the first CV, D41), then write the
/// patch over the overrides. Returns the new effective config.
pub fn apply_patch(config: &Path, backup: &Path, patch: &ProfilePatch) -> Result<Config, ProfileError> {
    let mut overrides = Overrides::load(config)?;
    if !backup.exists() {
        overrides.save(&backup.with_extension("json.tmp"))?;
        std::fs::rename(backup.with_extension("json.tmp"), backup)?;
    }
    for (path, value) in &patch.0 {
        overrides.set(path, value.clone())?;
    }
    let cfg = overrides.config()?;
    overrides.save(&config.with_extension("json.tmp"))?;
    std::fs::rename(config.with_extension("json.tmp"), config)?;
    Ok(cfg)
}

/// Restore the previous settings (spec §7.4): the backup becomes
/// `config.json` and is deleted.
pub fn restore_backup(config: &Path, backup: &Path) -> Result<Config, ProfileError> {
    if !backup.exists() {
        return Err(ProfileError::NoBackup);
    }
    let overrides = Overrides::load(backup)?;
    let cfg = overrides.config()?;
    std::fs::rename(backup, config)?;
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::parse::parse_cv;

    /// The sample CV (§15).
    const SAMPLE: &str = include_str!("../../../fixtures/cv/sample.txt");
    /// The all-Lithuanian sample CV.
    const SAMPLE_LT: &str = include_str!("../../../fixtures/cv/sample_lt.txt");

    /// The patch merged over defaults.
    fn applied(patch: &ProfilePatch) -> Config {
        let mut o = Overrides::new();
        for (k, v) in &patch.0 {
            o.set(k, v.clone()).unwrap();
        }
        o.config().unwrap()
    }

    #[test]
    fn senior_cv_patch() {
        let cv = parse_cv(SAMPLE, 2026);
        let cfg = applied(&build_profile_patch(&cv, &Config::default(), None));
        assert_eq!(cfg.keywords, cv.queries);
        assert!(cfg.profile.target_roles.contains(&"it project manager".to_string()));
        assert!(cfg.profile.target_roles.len() <= MAX_TARGET_ROLES);
        // No junior roles for a senior CV (§15).
        assert!(
            cfg.profile
                .target_roles
                .iter()
                .all(|r| !r.contains("junior") && !r.contains("trainee"))
        );
        assert!(cfg.exclude.contains(&"junior".to_string()) && cfg.exclude.contains(&"praktik".to_string()));
        assert_eq!(cfg.profile.seniority_good[0], "manager");
        assert!(cfg.profile.skill_groups.contains_key("ITSM/Support"));
        assert_eq!(
            cfg.profile.skill_groups["ITSM/Support"].len(),
            TAXONOMY[2].1.len(),
            "full taxonomy terms"
        );
        assert_eq!(cfg.profile.skill_groups_for_full, 4);
        assert_eq!(cfg.locations[0], "vilni");
        assert!(cfg.locations.contains(&"remote".to_string()));
        assert_eq!(cfg.profile.it_words[0], "it");
        assert!(cfg.profile.it_words.contains(&"support".to_string()));
        assert!(!cfg.profile.it_words.contains(&"manager".to_string()));
        // Norwegian known → Nordic bonus, no Nordic penalty; basic German still a penalty (D41).
        assert!(cfg.profile.language_bonus.contains(&"norsk".to_string()));
        assert!(cfg.profile.language_bonus.contains(&"scandinav".to_string()));
        assert!(
            !cfg.profile
                .language_penalty
                .iter()
                .any(|l| l == "swedish" || l == "danish")
        );
        assert!(cfg.profile.language_penalty.contains(&"german".to_string()));
        assert!(cfg.profile.language_penalty.contains(&"japanese".to_string()));
        assert!(cfg.profile.title_red_flags.contains_key(FLAG_DEVELOPER));
        assert!(!cfg.profile.custom_skills.is_empty() && cfg.profile.custom_skills.len() <= MAX_PREFILL_SKILLS);
    }

    #[test]
    fn lithuanian_cv_patch_has_twins() {
        let cv = parse_cv(SAMPLE_LT, 2026);
        let cfg = applied(&build_profile_patch(&cv, &Config::default(), None));
        assert_eq!(
            cfg.keyword_twins.get("projektų vadovė").map(String::as_str),
            Some("project manager")
        );
        assert!(cfg.profile.target_roles.contains(&"project manager".to_string()));
        assert_eq!(cfg.locations[0], "kaun");
        assert!(cfg.profile.language_bonus.contains(&"svedu".to_string()));
    }

    #[test]
    fn edits_flags_and_juniors() {
        let mut cv = parse_cv(
            "Dev\nSenior Software Engineer\nSales Account Manager\nJava, Python, React, SQL, Git",
            2026,
        );
        cv.senior = false;
        let edits = ApplyEdits {
            queries: vec![" pm ".into(), "pm".into(), "x".repeat(70)],
            groups: vec!["Software development".into()],
            custom_skills: vec!["jira".into()],
        };
        let cur = Config::default();
        let patch = build_profile_patch(&cv, &cur, Some(&edits));
        let cfg = applied(&patch);
        assert_eq!(cfg.keywords, ["pm".to_string(), "x".repeat(60)]);
        assert_eq!(
            cfg.profile.skill_groups.keys().collect::<Vec<_>>(),
            ["Software development"]
        );
        assert_eq!(cfg.profile.skill_groups_for_full, 1);
        assert_eq!(cfg.profile.custom_skills, ["jira"]);
        assert!(
            cfg.profile.title_red_flags.is_empty(),
            "developer and sales flags removed"
        );
        assert_eq!(cfg.profile.seniority_good[0], "junior");
        assert!(!patch.0.contains_key("exclude"), "no senior stop words");
        assert_eq!(groups_for_full(0, 2), 2);
        assert_eq!(groups_for_full(10, 1), 4);
        assert_eq!(groups_for_full(3, 1), 2);
    }

    #[test]
    fn apply_and_restore() {
        let dir = tempfile::tempdir().unwrap();
        let (config, backup) = (dir.path().join("config.json"), dir.path().join("config.backup.json"));
        std::fs::write(&config, r#"{"min_score": 0.7, "keywords": ["old"]}"#).unwrap();
        let cv = parse_cv(SAMPLE, 2026);
        let patch = build_profile_patch(&cv, &Config::default(), None);
        let cfg = apply_patch(&config, &backup, &patch).unwrap();
        assert_eq!(cfg.keywords, cv.queries);
        assert!((cfg.min_score - 0.7).abs() < 1e-9, "other overrides kept");
        assert!(std::fs::read_to_string(&backup).unwrap().contains("old"));
        // A second apply keeps the first backup.
        apply_patch(&config, &backup, &patch).unwrap();
        assert!(std::fs::read_to_string(&backup).unwrap().contains("old"));
        let back = restore_backup(&config, &backup).unwrap();
        assert_eq!(back.keywords, ["old"]);
        assert!(!backup.exists());
        assert_eq!(restore_backup(&config, &backup).unwrap_err().code(), "NO_BACKUP");
        // No config yet → empty backup; restore gives defaults.
        std::fs::remove_file(&config).unwrap();
        apply_patch(&config, &backup, &patch).unwrap();
        assert_eq!(std::fs::read_to_string(&backup).unwrap().trim(), "{}");
        assert!(restore_backup(&config, &backup).unwrap().keywords.is_empty());
    }

    #[test]
    fn state_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cv_profile.json");
        assert!(load_state(&path).unwrap().is_none());
        let cv = parse_cv(SAMPLE, 2026);
        let state = CvState {
            file_name: "cv.pdf".into(),
            uploaded_at: "2026-12-08T10:00:00Z".into(),
            patch: build_profile_patch(&cv, &Config::default(), None),
            profile: cv,
            applied: true,
            applied_at: Some("2026-12-08T10:01:00Z".into()),
        };
        save_state(&path, &state).unwrap();
        assert_eq!(load_state(&path).unwrap(), Some(state));
        std::fs::write(&path, "{").unwrap();
        assert_eq!(load_state(&path).unwrap_err().code(), "CV_PROFILE_ERROR");
    }
}
