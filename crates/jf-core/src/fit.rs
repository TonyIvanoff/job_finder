//! Fit analysis (spec §6.2): how well a job matches the user's profile, 0–1.
//! Plan tasks 1.6.1 (role) … 1.6.4 (assembly), plus the quick title score
//! that picks detail pages to open (task 1.6.5).
//!
//! Pure functions only — no I/O, no clock.

use crate::config::{Config, ProfileConfig};
use crate::job::JobText;
use crate::text::{has_term, norm, slug_words};
use regex::Regex;
use std::collections::BTreeMap;

/// The text the title-based rules read: the title plus the URL slug words,
/// normalised (the old `analyze`'s `title`). Slugs often carry the full role
/// name when the visible title is shortened.
pub fn title_text(job: &JobText<'_>) -> String {
    norm(&format!("{} {}", job.title, slug_words(job.url)))
}

/// The text the skill and language rules read: title, company, details and
/// the full description, normalised (the old `analyze`'s `text`).
pub fn job_text(job: &JobText<'_>) -> String {
    norm(&[job.title, job.company, job.details, job.description].join(" "))
}

/// Does any non-blank term of `terms` match `text` (job word-start rule,
/// [`has_term`])?
///
/// Blank terms are skipped: `has_term("")` matches any text with a word
/// character (an old-app quirk), so one stray empty list entry would
/// otherwise hit every job.
pub(crate) fn any_term(terms: &[String], text: &str) -> bool {
    terms.iter().any(|t| term_hits(t, text))
}

/// [`has_term`] for one profile term, with blank terms never matching (see
/// [`any_term`]).
fn term_hits(term: &str, text: &str) -> bool {
    !term.trim().is_empty() && has_term(term, text)
}

/// Role component (spec §6.2, task 1.6.1), on the [`title_text`]: 1.0 if any
/// `target_roles` entry matches; else 0.6 if a `role_words` entry **and** an
/// `it_words` (domain) entry match, 0.3 for a role word only, 0.2 for a
/// domain word only, 0.0 for neither.
pub fn role_score(title: &str, profile: &ProfileConfig) -> f64 {
    if any_term(&profile.target_roles, title) {
        return 1.0;
    }
    match (any_term(&profile.role_words, title), any_term(&profile.it_words, title)) {
        (true, true) => 0.6,
        (true, false) => 0.3,
        (false, true) => 0.2,
        (false, false) => 0.0,
    }
}

/// Most hit terms kept per matched skill group (spec §6.2: "keep up to 4 hit
/// terms per matched group").
const MAX_TERMS_PER_GROUP: usize = 4;

/// Skills component and its explanation (spec §6.2, task 1.6.2).
#[derive(Debug, Clone, PartialEq)]
pub struct SkillMatch {
    /// Skills component, 0–1.
    pub score: f64,
    /// Matched skill group → up to 4 of its terms found, in list order.
    pub matched: BTreeMap<String, Vec<String>>,
    /// Skill groups with no term found, in group order.
    pub missing: Vec<String>,
    /// The user's custom skills found in the job, as entered.
    pub custom_hits: Vec<String>,
}

/// Skills component (spec §6.2, task 1.6.2), on the [`job_text`].
///
/// Group coverage = matched groups / `skill_groups_for_full` (divisor at least
/// 1, result capped at 1). With non-blank custom skills, custom coverage =
/// hits / min(count, `custom_skills_for_full`) (divisor at least 1, capped at
/// 1), and the score is the average of both — or custom coverage alone when
/// there are no skill groups. Without custom skills the score is group
/// coverage.
pub fn skill_score(text: &str, profile: &ProfileConfig) -> SkillMatch {
    let mut matched = BTreeMap::new();
    let mut missing = Vec::new();
    for (group, terms) in &profile.skill_groups {
        let hits: Vec<String> = terms
            .iter()
            .filter(|t| term_hits(t, text))
            .take(MAX_TERMS_PER_GROUP)
            .cloned()
            .collect();
        if hits.is_empty() {
            missing.push(group.clone());
        } else {
            matched.insert(group.clone(), hits);
        }
    }
    let group_cov = coverage(matched.len(), profile.skill_groups_for_full as usize);

    let custom: Vec<&String> = profile.custom_skills.iter().filter(|c| !c.trim().is_empty()).collect();
    let custom_hits: Vec<String> = custom
        .iter()
        .filter(|c| term_hits(c, text))
        .map(|c| (*c).clone())
        .collect();
    let score = if custom.is_empty() {
        group_cov
    } else {
        let need = custom.len().min(profile.custom_skills_for_full as usize);
        let custom_cov = coverage(custom_hits.len(), need);
        if profile.skill_groups.is_empty() {
            custom_cov
        } else {
            (group_cov + custom_cov) / 2.0
        }
    };

    SkillMatch {
        score,
        matched,
        missing,
        custom_hits,
    }
}

/// `hits / max(1, need)`, capped at 1.
#[allow(clippy::cast_precision_loss)] // counts are tiny
fn coverage(hits: usize, need: usize) -> f64 {
    (hits as f64 / need.max(1) as f64).min(1.0)
}

// ---- language, seniority, red flags, flags (task 1.6.3) ---------------------

/// A flag explaining a fit result (spec §6.2). Stored as its English
/// [`text`](FitFlag::text) and translated at display time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FitFlag {
    /// The job requires a penalty language (normalised name, e.g. "german").
    LanguageRequired(String),
    /// The title has a "low" seniority word.
    BelowLevel,
    /// A `title_red_flags` category matched (its configured name).
    RedFlag(String),
    /// The job has no description; only title-level fields were analysed.
    TitleOnly,
}

impl FitFlag {
    /// The stored flag text (the old app's flag strings).
    pub fn text(&self) -> String {
        match self {
            Self::LanguageRequired(lang) => format!("language required: {lang}"),
            Self::BelowLevel => "below your level".to_string(),
            Self::RedFlag(name) => name.clone(),
            Self::TitleOnly => "title-only analysis".to_string(),
        }
    }
}

/// Level words before a penalty language ("fluent German", "good command of
/// French"); the language follows within 25 word/space/`,`/`/`/`-` chars.
const LEVEL_BEFORE_LANG: &str =
    r"\b(fluent|native|advanced|proficient|excellent|good|business|working)\b[\w\s,/-]{0,25}\b";

/// Requirement words after a penalty language ("German speaking", "vokiečių
/// kalba", "French required").
const REQUIREMENT_AFTER_LANG: &str = r"\w*[\s-]+(speaking|language|kalb|speaker|required)";

/// The penalty-language patterns, compiled once per profile and reused for
/// every job (the old `lang_penalty_hit`).
#[derive(Debug, Clone)]
pub struct LanguageRules {
    /// Normalised language → its two requirement patterns, in list order.
    penalty: Vec<(String, Regex, Regex)>,
}

impl LanguageRules {
    /// Compile the patterns for `profile.language_penalty`. Blank entries are
    /// skipped; the language text is regex-escaped (the old app inserted it
    /// raw), and an entry whose pattern still fails to compile is skipped
    /// rather than aborting the scan.
    pub fn new(profile: &ProfileConfig) -> Self {
        let penalty = profile
            .language_penalty
            .iter()
            .map(|l| norm(l.trim()))
            .filter(|l| !l.is_empty())
            .filter_map(|lang| {
                let esc = regex::escape(&lang);
                let before = Regex::new(&format!("{LEVEL_BEFORE_LANG}{esc}")).ok()?;
                let after = Regex::new(&format!(r"\b{esc}{REQUIREMENT_AFTER_LANG}")).ok()?;
                Some((lang, before, after))
            })
            .collect();
        Self { penalty }
    }

    /// The first penalty language (in list order) the normalised job text
    /// requires, if any.
    pub fn penalty_hit(&self, text: &str) -> Option<&str> {
        self.penalty
            .iter()
            .find(|(_, before, after)| before.is_match(text) || after.is_match(text))
            .map(|(lang, _, _)| lang.as_str())
    }
}

/// Language component (spec §6.2, task 1.6.3), on the [`job_text`]: 0.0 plus
/// a [`FitFlag::LanguageRequired`] if a penalty language is required; else
/// 1.0 if any `language_bonus` entry appears; else 0.5.
pub fn language_score(text: &str, profile: &ProfileConfig, rules: &LanguageRules) -> (f64, Option<FitFlag>) {
    if let Some(lang) = rules.penalty_hit(text) {
        (0.0, Some(FitFlag::LanguageRequired(lang.to_string())))
    } else if any_term(&profile.language_bonus, text) {
        (1.0, None)
    } else {
        (0.5, None)
    }
}

/// Seniority component (spec §6.2, task 1.6.3), on the [`title_text`]: 1.0
/// for a `seniority_good` word; else 0.4 plus [`FitFlag::BelowLevel`] for a
/// `seniority_low` word; else 0.6.
pub fn seniority_score(title: &str, profile: &ProfileConfig) -> (f64, Option<FitFlag>) {
    if any_term(&profile.seniority_good, title) {
        (1.0, None)
    } else if any_term(&profile.seniority_low, title) {
        (0.4, Some(FitFlag::BelowLevel))
    } else {
        (0.6, None)
    }
}

/// Red-flag categories hit by the [`title_text`] (spec §6.2, task 1.6.3), in
/// category order. Each costs `red_flag_penalty`; none apply when the role
/// matched a target role (`role >= 1.0`).
pub fn red_flags(title: &str, profile: &ProfileConfig, role: f64) -> Vec<FitFlag> {
    if role >= 1.0 {
        return Vec::new();
    }
    profile
        .title_red_flags
        .iter()
        .filter(|(_, terms)| any_term(terms, title))
        .map(|(name, _)| FitFlag::RedFlag(name.clone()))
        .collect()
}

/// Whether only title-level fields can be analysed: the job has no
/// description (the old `not job.get("description")`).
pub fn is_title_only(job: &JobText<'_>) -> bool {
    job.description.is_empty()
}

// ---- assembly (task 1.6.4) ---------------------------------------------------

/// The fit of one job and its explanation (spec §6.2 "Output per job").
#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    /// Weighted fit minus red-flag penalties, clamped to 0–1.
    pub fit: f64,
    /// Role component, 0–1.
    pub role: f64,
    /// Skills component, 0–1.
    pub skills: f64,
    /// Language component, 0–1.
    pub language: f64,
    /// Seniority component, 0–1.
    pub seniority: f64,
    /// Matched skill group → up to 4 terms found.
    pub matched: BTreeMap<String, Vec<String>>,
    /// Skill groups with no term found.
    pub missing: Vec<String>,
    /// The user's custom skills found in the job.
    pub custom_hits: Vec<String>,
    /// Flags, in the old app's order: language, seniority, red flags, title-only.
    pub flags: Vec<FitFlag>,
}

/// Fit analysis for one profile: holds the compiled [`LanguageRules`] so a
/// scan compiles them once and analyses every job with the same analyzer.
#[derive(Debug, Clone)]
pub struct FitAnalyzer<'a> {
    /// The profile every job is matched against.
    profile: &'a ProfileConfig,
    /// The profile's compiled penalty-language patterns.
    rules: LanguageRules,
}

impl<'a> FitAnalyzer<'a> {
    /// Prepare an analyzer for `profile`.
    pub fn new(profile: &'a ProfileConfig) -> Self {
        Self {
            profile,
            rules: LanguageRules::new(profile),
        }
    }

    /// Analyse one job (spec §6.2, task 1.6.4; the old `analyze`):
    /// `fit = w.role·role + w.skills·skills + w.language·language +
    /// w.seniority·seniority − red_flag_penalty × red-flag categories hit`,
    /// clamped to 0–1, with weights from `profile.fit_weights`.
    pub fn analyze(&self, job: &JobText<'_>) -> Analysis {
        let p = self.profile;
        let title = title_text(job);
        let text = job_text(job);

        let role = role_score(&title, p);
        let skills = skill_score(&text, p);
        let (language, lang_flag) = language_score(&text, p, &self.rules);
        let (seniority, sen_flag) = seniority_score(&title, p);
        let red = red_flags(&title, p, role);

        let w = &p.fit_weights;
        #[allow(clippy::cast_precision_loss)] // a handful of categories
        let penalty = p.red_flag_penalty * red.len() as f64;
        let fit = w.role * role + w.skills * skills.score + w.language * language + w.seniority * seniority - penalty;

        let mut flags: Vec<FitFlag> = lang_flag.into_iter().chain(sen_flag).collect();
        flags.extend(red);
        if is_title_only(job) {
            flags.push(FitFlag::TitleOnly);
        }

        Analysis {
            fit: fit.clamp(0.0, 1.0),
            role,
            skills: skills.score,
            language,
            seniority,
            matched: skills.matched,
            missing: skills.missing,
            custom_hits: skills.custom_hits,
            flags,
        }
    }
}

/// Analyse one job against `cfg.profile` (task 1.6.4). Compiles the language
/// rules on every call — for many jobs build one [`FitAnalyzer`] instead.
pub fn analyze(job: &JobText<'_>, cfg: &Config) -> Analysis {
    FitAnalyzer::new(&cfg.profile).analyze(job)
}

// ---- quick title score (task 1.6.5) ------------------------------------------

/// Quick title score for choosing which detail pages to open (spec §5 step 6,
/// task 1.6.5; the old `quick_title_score`), on the [`title_text`]: 3 if a
/// target role matches, +1 for a role word, +1 for a domain word, +1 per
/// search keyword found. Jobs scoring 0 are not opened; the rest are opened
/// highest first, up to the per-site caps.
pub fn quick_title_score(job: &JobText<'_>, cfg: &Config) -> u32 {
    let p = &cfg.profile;
    let title = title_text(job);
    let target = if any_term(&p.target_roles, &title) { 3 } else { 0 };
    let role_word = u32::from(any_term(&p.role_words, &title));
    let domain_word = u32::from(any_term(&p.it_words, &title));
    let keywords = cfg.keywords.iter().filter(|k| term_hits(k, &title)).count();
    target + role_word + domain_word + u32::try_from(keywords).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A profile with the given target roles and domain words; default role
    /// words (manager, lead, head, vadov, director, owner, coordinator).
    fn profile(targets: &[&str], domain: &[&str]) -> ProfileConfig {
        let v = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect();
        ProfileConfig {
            target_roles: v(targets),
            it_words: v(domain),
            ..Default::default()
        }
    }

    /// The title text joins the title and the URL slug words, normalised.
    #[test]
    fn title_text_joins_slug() {
        let job = JobText {
            title: "Vadovė",
            url: "https://cv.lt/darbas/123/it-project-manager-vilnius?x=1",
            ..Default::default()
        };
        assert_eq!(title_text(&job), "vadove darbas it project manager vilnius");
    }

    /// Every level of the role ladder.
    #[test]
    fn role_score_levels() {
        let p = profile(&["project manager"], &["delivery", "support"]);
        let r = |t: &str| role_score(&norm(t), &p);
        assert_eq!(r("Senior Project Manager"), 1.0);
        assert_eq!(r("Delivery Lead"), 0.6);
        assert_eq!(r("Office manager"), 0.3);
        assert_eq!(r("Support specialist"), 0.2);
        assert_eq!(r("Accountant"), 0.0);
        // Lithuanian feminine form still hits the "vadov" stem.
        assert_eq!(r("Projektų vadovė"), 0.3);
        // A target role hit wins even with role + domain words present.
        assert_eq!(r("Project manager, delivery"), 1.0);
    }

    /// The slug words count: a short title with the role in the URL.
    #[test]
    fn role_score_uses_slug() {
        let p = profile(&["project manager"], &[]);
        let job = JobText {
            title: "PM",
            url: "https://x.lt/jobs/senior-project-manager-42",
            ..Default::default()
        };
        assert_eq!(role_score(&title_text(&job), &p), 1.0);
    }

    /// Blank list entries never match; no profile terms → 0.
    #[test]
    fn role_score_ignores_blank_terms() {
        let p = ProfileConfig {
            target_roles: vec![String::new(), "  ".into()],
            role_words: vec![],
            it_words: vec![String::new()],
            ..Default::default()
        };
        assert_eq!(role_score("anything at all", &p), 0.0);
    }

    /// Skill groups from `(name, terms)` pairs.
    fn groups(gs: &[(&str, &[&str])]) -> BTreeMap<String, Vec<String>> {
        gs.iter()
            .map(|(g, ts)| (g.to_string(), ts.iter().map(|t| t.to_string()).collect()))
            .collect()
    }

    /// Strings from `&str`s.
    fn strings(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|s| s.to_string()).collect()
    }

    /// The job text joins title, company, details and description.
    #[test]
    fn job_text_joins_fields() {
        let job = JobText {
            title: "PM",
            company: "UAB Ąžuolas",
            details: "Vilnius",
            description: "Jira",
            url: "https://ignored.example",
        };
        assert_eq!(job_text(&job), "pm uab azuolas vilnius jira");
    }

    /// Group coverage: matched / for_full, capped; ≤4 terms kept per group;
    /// missing groups listed.
    #[test]
    fn skill_score_groups() {
        let p = ProfileConfig {
            skill_groups: groups(&[
                ("Agile", &["scrum", "kanban", "safe", "jira", "confluence"]),
                ("Data", &["sql", "power bi"]),
                ("Cloud", &["aws", "azure"]),
            ]),
            skill_groups_for_full: 4,
            ..Default::default()
        };
        let text = norm("Scrum, Kanban, SAFe, Jira, Confluence and SQL");
        let m = skill_score(&text, &p);
        assert_eq!(m.score, 0.5); // 2 of 4
        assert_eq!(m.matched["Agile"], strings(&["scrum", "kanban", "safe", "jira"]));
        assert_eq!(m.matched["Data"], strings(&["sql"]));
        assert_eq!(m.missing, strings(&["Cloud"]));
        assert!(m.custom_hits.is_empty());

        // Capped at 1; for_full 0 behaves as 1.
        let p1 = ProfileConfig {
            skill_groups_for_full: 0,
            ..p
        };
        assert_eq!(skill_score(&text, &p1).score, 1.0);
    }

    /// Spec §15 / old suite: custom skills raise the skills score and all 4
    /// custom hits are found.
    #[test]
    fn skill_score_custom_skills() {
        let job = JobText {
            title: "IT Service Delivery Manager",
            details: "Vilnius",
            description: "Jira, SQL, Power BI, stakeholder management.",
            ..Default::default()
        };
        let text = job_text(&job);
        let base = skill_score(&text, &ProfileConfig::default());
        assert_eq!(base.score, 0.0);

        let p = ProfileConfig {
            custom_skills: strings(&["jira", "sql", "power bi", "stakeholder management"]),
            ..Default::default()
        };
        let boosted = skill_score(&text, &p);
        assert!(boosted.score > base.score);
        assert_eq!(boosted.score, 1.0); // custom only (no groups): 4 / min(4, 5)
        assert_eq!(boosted.custom_hits.len(), 4);
    }

    /// Both present: the average of group and custom coverage; custom divisor
    /// is min(count, custom_skills_for_full); blank custom skills ignored.
    #[test]
    fn skill_score_average_and_divisor() {
        let p = ProfileConfig {
            skill_groups: groups(&[("Agile", &["scrum"]), ("Cloud", &["aws"])]),
            skill_groups_for_full: 2,
            custom_skills: strings(&["jira", "sql", "excel", "sap", "tableau", "go", "  ", ""]),
            custom_skills_for_full: 5,
            ..Default::default()
        };
        let text = norm("Scrum team using Jira, SQL and Excel");
        let m = skill_score(&text, &p);
        // groups 1/2 = 0.5; custom 3 / min(6, 5) = 0.6 → 0.55
        assert!((m.score - 0.55).abs() < 1e-9);
        assert_eq!(m.custom_hits, strings(&["jira", "sql", "excel"]));
    }

    /// Penalty-language patterns: level word before, requirement word after,
    /// LT forms, list order; plain mentions don't count.
    #[test]
    fn language_penalty_patterns() {
        let p = ProfileConfig {
            language_penalty: strings(&["German", "vokieciu", "French", " ", ""]),
            ..Default::default()
        };
        let rules = LanguageRules::new(&p);
        let hit = |t: &str| rules.penalty_hit(&norm(t)).map(str::to_string);
        assert_eq!(hit("Fluent German is a must"), Some("german".into()));
        assert_eq!(hit("Good written and spoken French"), Some("french".into()));
        assert_eq!(hit("German-speaking market"), Some("german".into()));
        assert_eq!(hit("Vokiečių kalbos žinios"), Some("vokieciu".into()));
        assert_eq!(hit("French required"), Some("french".into()));
        // List order wins over text order.
        assert_eq!(hit("native French, fluent German"), Some("german".into()));
        // Mentions without a level/requirement word don't count; the level
        // word must be within 25 chars of the language.
        assert_eq!(hit("Our German office is in Berlin"), None);
        assert_eq!(hit("Excellent communication skills and a team of peers, German"), None);
        // 31 chars between "good" and the language: past the 25-char window.
        assert_eq!(hit("Good command of written and spoken French"), None);
    }

    /// Language score: penalty 0 + flag, bonus 1.0, else 0.5.
    #[test]
    fn language_score_levels() {
        let p = ProfileConfig {
            language_penalty: strings(&["german"]),
            language_bonus: strings(&["english", "russian"]),
            ..Default::default()
        };
        let rules = LanguageRules::new(&p);
        let ls = |t: &str| language_score(&norm(t), &p, &rules);
        assert_eq!(
            ls("Fluent German and English"),
            (0.0, Some(FitFlag::LanguageRequired("german".into())))
        );
        assert_eq!(ls("Russian is a plus"), (1.0, None));
        assert_eq!(ls("Lithuanian team"), (0.5, None));
        assert_eq!(
            FitFlag::LanguageRequired("german".into()).text(),
            "language required: german"
        );
    }

    /// Seniority ladder on the default word lists.
    #[test]
    fn seniority_score_levels() {
        let p = ProfileConfig::default();
        let ss = |t: &str| seniority_score(&norm(t), &p);
        assert_eq!(ss("Senior Analyst"), (1.0, None));
        assert_eq!(ss("Customer Support Agent"), (0.4, Some(FitFlag::BelowLevel)));
        assert_eq!(ss("Analyst"), (0.6, None));
        // A good word wins over a low word.
        assert_eq!(ss("Lead Specialist"), (1.0, None));
        assert_eq!(FitFlag::BelowLevel.text(), "below your level");
    }

    /// Red flags on the default categories; suppressed when role = 1.0.
    #[test]
    fn red_flags_categories() {
        let p = ProfileConfig::default();
        let title = norm("Senior Backend Developer");
        let flags = red_flags(&title, &p, 0.3);
        assert_eq!(flags, vec![FitFlag::RedFlag("developer role (coding)".into())]);
        assert!(red_flags(&title, &p, 1.0).is_empty());

        let both = red_flags(&norm("Sales engineer & frontend developer"), &p, 0.0);
        assert_eq!(both.len(), 2);
        assert!(red_flags(&norm("Project manager"), &p, 0.3).is_empty());
    }

    /// Title-only: no description at all.
    #[test]
    fn title_only_flag() {
        let mut job = JobText {
            title: "PM",
            ..Default::default()
        };
        assert!(is_title_only(&job));
        job.description = "Jira";
        assert!(!is_title_only(&job));
        assert_eq!(FitFlag::TitleOnly.text(), "title-only analysis");
    }

    /// The old suite's job: an IT service delivery manager posting.
    fn delivery_job() -> JobText<'static> {
        JobText {
            title: "IT Service Delivery Manager",
            url: "https://x.lt/a",
            details: "Vilnius",
            description: "Jira, SQL, Power BI, stakeholder management.",
            ..Default::default()
        }
    }

    /// Spec §15 / old suite: custom skills raise fit and all 4 are found.
    #[test]
    fn analyze_custom_skills_raise_fit() {
        let mut cfg = Config::default();
        let base = analyze(&delivery_job(), &cfg).fit;
        cfg.profile.custom_skills = strings(&["jira", "sql", "power bi", "stakeholder management"]);
        let boosted = analyze(&delivery_job(), &cfg);
        assert!(boosted.fit > base);
        assert_eq!(boosted.custom_hits.len(), 4);
    }

    /// The weighted sum with default weights 0.40 / 0.35 / 0.10 / 0.15.
    #[test]
    fn analyze_weighted_sum() {
        let cfg = Config::default();
        // Default profile: role word "manager" only → 0.3; no groups/custom →
        // skills 0; no bonus/penalty → 0.5; "manager" is a good level → 1.0.
        let a = analyze(&delivery_job(), &cfg);
        assert_eq!((a.role, a.skills, a.language, a.seniority), (0.3, 0.0, 0.5, 1.0));
        let want = 0.40 * 0.3 + 0.35 * 0.0 + 0.10 * 0.5 + 0.15 * 1.0;
        assert!((a.fit - want).abs() < 1e-9, "{} vs {want}", a.fit);
        assert!(a.flags.is_empty());

        // Custom weights are used.
        let mut cfg = Config::default();
        cfg.profile.fit_weights.role = 1.0;
        cfg.profile.fit_weights.skills = 0.0;
        cfg.profile.fit_weights.language = 0.0;
        cfg.profile.fit_weights.seniority = 0.0;
        assert!((analyze(&delivery_job(), &cfg).fit - 0.3).abs() < 1e-9);
    }

    /// Spec §15: a red-flag title loses `red_flag_penalty` and is flagged;
    /// a target-role hit suppresses it.
    #[test]
    fn analyze_red_flag_penalty() {
        let mut cfg = Config::default();
        let job = JobText {
            title: "Sales Manager",
            description: "B2B",
            ..Default::default()
        };
        let a = analyze(&job, &cfg);
        // 0.40·0.3 + 0 + 0.10·0.5 + 0.15·1.0 − 0.4 = −0.08 → clamped to 0.
        assert_eq!(a.fit, 0.0);
        assert_eq!(a.flags, vec![FitFlag::RedFlag("sales".into())]);

        cfg.profile.target_roles = strings(&["sales manager"]);
        let a = analyze(&job, &cfg);
        assert!(a.flags.is_empty());
        assert!((a.fit - (0.40 + 0.05 + 0.15)).abs() < 1e-9);
    }

    /// Spec §15: a required penalty language zeroes the language component
    /// and is flagged; flags come in the old order and the fit is clamped.
    #[test]
    fn analyze_language_penalty_and_flag_order() {
        let cfg = Config::default();
        let job = JobText {
            title: "Customer Support Agent",
            ..Default::default()
        };
        let a = analyze(&job, &cfg);
        assert_eq!(a.flags, vec![FitFlag::BelowLevel, FitFlag::TitleOnly]);

        let job = JobText {
            title: "Support Agent, sales",
            description: "Fluent German required.",
            ..Default::default()
        };
        let a = analyze(&job, &cfg);
        assert_eq!(a.language, 0.0);
        assert_eq!(
            a.flags,
            vec![
                FitFlag::LanguageRequired("german".into()),
                FitFlag::BelowLevel,
                FitFlag::RedFlag("sales".into()),
            ]
        );
        assert_eq!(a.fit, 0.0);
    }

    /// Fit is clamped at 1 even with weights summing above 1.
    #[test]
    fn analyze_clamps_high() {
        let mut cfg = Config::default();
        cfg.profile.fit_weights.role = 2.0;
        cfg.profile.target_roles = strings(&["delivery manager"]);
        assert_eq!(analyze(&delivery_job(), &cfg).fit, 1.0);
    }

    /// Every part of the quick title score, including the URL slug.
    #[test]
    fn quick_title_score_parts() {
        let cfg = Config {
            keywords: strings(&["project manager", "scrum", "service delivery", ""]),
            profile: ProfileConfig {
                target_roles: strings(&["delivery manager"]),
                it_words: strings(&["delivery"]),
                ..Default::default()
            },
            ..Default::default()
        };
        let score = |title: &'static str, url: &'static str| {
            quick_title_score(
                &JobText {
                    title,
                    url,
                    ..Default::default()
                },
                &cfg,
            )
        };
        // target 3 + role word 1 + domain word 1 + keyword "service delivery" 1.
        assert_eq!(score("IT Service Delivery Manager", ""), 6);
        // role word "manager" + keyword "project manager".
        assert_eq!(score("Project Manager", ""), 2);
        // keyword from the slug only.
        assert_eq!(score("Job #42", "https://x.lt/jobs/scrum-master-42"), 1);
        // nothing → 0: never opened.
        assert_eq!(score("Accountant", "https://x.lt/a"), 0);
    }
}
