//! Fit analysis (spec §6.2): how well a job matches the user's profile, 0–1.
//! Plan tasks 1.6.1 (role) … 1.6.4 (assembly).
//!
//! Pure functions only — no I/O, no clock.

use crate::config::ProfileConfig;
use crate::job::JobText;
use crate::text::{has_term, norm, slug_words};

/// The text the title-based rules read: the title plus the URL slug words,
/// normalised (the old `analyze`'s `title`). Slugs often carry the full role
/// name when the visible title is shortened.
pub fn title_text(job: &JobText<'_>) -> String {
    norm(&format!("{} {}", job.title, slug_words(job.url)))
}

/// Does any non-blank term of `terms` match `text` (job word-start rule,
/// [`has_term`])?
///
/// Blank terms are skipped: `has_term("")` matches any text with a word
/// character (an old-app quirk), so one stray empty list entry would
/// otherwise hit every job.
pub(crate) fn any_term(terms: &[String], text: &str) -> bool {
    terms.iter().any(|t| !t.trim().is_empty() && has_term(t, text))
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
}
