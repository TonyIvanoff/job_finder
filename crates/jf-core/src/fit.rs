//! Fit analysis (spec §6.2): how well a job matches the user's profile, 0–1.
//! Plan tasks 1.6.1 (role) … 1.6.4 (assembly).
//!
//! Pure functions only — no I/O, no clock.

use crate::config::ProfileConfig;
use crate::job::JobText;
use crate::text::{has_term, norm, slug_words};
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
}
