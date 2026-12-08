//! Text normalisation, term matching and job-URL slug words
//! (spec §6.1–§6.2, plan tasks 1.2.1–1.2.4).
//!
//! Pure functions only — no I/O, no clock — so matching behaves identically on
//! every OS (CLAUDE.md "Code").

use regex::Regex;
use unicode_normalization::{UnicodeNormalization, char::canonical_combining_class};

/// Normalise text for matching (spec §6.1, task 1.2.1): Unicode **NFKD**
/// decomposition, **strip combining marks** (diacritics), **lowercase** — so
/// `Vadovė` normalises to a form where `vadov` matches from the start of a
/// word (`vadove`).
///
/// NFKD →
/// drop every character with a non-zero canonical combining class → `.lower()`,
/// in that order. `unicode-normalization`'s `char::canonical_combining_class`
/// is read from the Unicode Character Database, so every
/// diacritic that matters in LT/EN/RU job text (`ė į ū š ž č`, `ё й`) is
/// stripped, and `İ` (U+0130) normalises to a plain `i` because its dot-above
/// decomposes into a mark that is dropped before lowercasing.
pub fn norm(text: &str) -> String {
    text.chars()
        .nfkd()
        .filter(|c| canonical_combining_class(*c) == 0)
        .collect::<String>()
        .to_lowercase()
}

/// Word character for the boundary rules: a letter, digit or `_` — the
/// practical LT/EN/RU subset of regex `\w`. Combining marks never
/// reach this check: [`norm`] already stripped them from both sides.
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Term match (spec §6.1, plan task 1.2.2): the term matches **from the start
/// of a word**; terms of **≤3 chars must match a whole word** (`sla` ≠
/// `slack`). Both sides are normalised with [`norm`] first, so `vadov` matches
/// `Vadovė`. Normalising here keeps the function self-contained, and
/// [`norm`] is idempotent, so a hot loop may pre-normalise the text once and
/// still pass it in.
///
/// Boundary rules are explicit char checks, not regex (CLAUDE.md: the `regex`
/// crate has no look-behind — the same infrastructure serves [`has_term_cv`]).
/// "Word start" = position 0 or a non-word char before; "whole word" = end of
/// text or a non-word char after. Empty term: matches only when the text
/// contains a word character (a `\b`…`\b` word-boundary semantic).
pub fn has_term(term: &str, text: &str) -> bool {
    match_term(term, text, false)
}

/// CV-text term match (spec §6.1, plan task 1.2.3): [`has_term`] **plus** the
/// char before the term must not be `+`, `#` or `.` either — the
/// look-behind `(?<![\w+#.])`, written as explicit checks. Glued tokens therefore never
/// count: `net` does not hit `.net` or `asp.net`, `android` does not hit
/// `ios+android`. A hyphen is not glue (`objective-c` still hits `c`), and the
/// block is on the left only: `c` hits `c#` at the start of the token. The CV
/// left boundary is a subset of the job rule's, so every [`has_term`] match
/// with a non-glued left boundary is also a [`has_term_cv`] match.
pub fn has_term_cv(term: &str, text: &str) -> bool {
    match_term(term, text, true)
}

/// Shared implementation of [`has_term`] and [`has_term_cv`]. `cv` adds the
/// CV left-glue block ([`cv_glue`]) on top of the word-start rule; everything
/// else — normalisation of both sides, the empty-term quirk, the whole-word
/// tail for ≤3-char terms — is identical.
fn match_term(term: &str, text: &str, cv: bool) -> bool {
    let term = norm(term);
    let text = norm(text);
    if term.is_empty() {
        return text.chars().any(is_word_char);
    }
    !term_positions(&term, &text, cv, true).is_empty()
}

/// Byte offsets in `text` (already normalised with [`norm`]) where the
/// normalised `term` matches under the CV rule ([`has_term_cv`]). Empty term
/// → none. Used where the CV parser needs what follows a match (spec §7.2
/// "within 30 chars after the language").
pub fn find_term_cv(term: &str, text: &str) -> Vec<usize> {
    let term = norm(term);
    if term.is_empty() {
        return Vec::new();
    }
    term_positions(&term, text, true, false)
}

/// Match offsets of a non-empty normalised `term` in normalised `text`;
/// `first_only` stops at the first hit.
fn term_positions(term: &str, text: &str, cv: bool, first_only: bool) -> Vec<usize> {
    let whole_word = term.chars().count() <= 3;
    let mut out = Vec::new();
    for (i, _) in text.char_indices() {
        if !text[i..].starts_with(term) {
            continue;
        }
        let free_before = match text[..i].chars().next_back() {
            None => true,
            Some(c) => !(is_word_char(c) || cv && cv_glue(c)),
        };
        let word_end = !whole_word || text[i + term.len()..].chars().next().is_none_or(|c| !is_word_char(c));
        if free_before && word_end {
            out.push(i);
            if first_only {
                break;
            }
        }
    }
    out
}

/// The CV rule's extra left-glue characters (spec §6.1, task 1.2.3): `+`, `#`,
/// `.` — excluded on top of word chars. Its `\w` class includes digits and `_`, broader than the
/// spec's "letter, `+`, `#` or `.`" — a deliberate choice (plan
/// task 1.2.3) so `2fa`-style glued tokens never count.
fn cv_glue(c: char) -> bool {
    matches!(c, '+' | '#' | '.')
}

/// Words from a job URL's path (plan task 1.2.4): the URL's **path** with
/// every run of `-`, `/` and digits replaced by a single space, stripped.
/// Feeds the title fallback ("words from the URL
/// slug", spec §4) and the match text `title + " " + slug_words(url)`
/// (spec §6.2 role), so the case is preserved here and [`norm`] folds it
/// later. Dots survive: `joboffers.php` stays one word.
pub fn slug_words(url: &str) -> String {
    let mut out = String::new();
    let mut in_separator = false;
    for c in url_path(url).chars() {
        if is_slug_separator(c) {
            in_separator = true;
            continue;
        }
        if in_separator && !out.is_empty() {
            out.push(' ');
        }
        in_separator = false;
        out.push(c);
    }
    out
}

/// A slug separator: `-`, `/` or a digit. `char::is_numeric` (the std Numeric property,
/// `Nd` ∪ `No` ∪ `Nl`) is the closest std predicate and covers every
/// Unicode digit — job-site URLs are ASCII, so the extra
/// categories never occur in practice.
fn is_slug_separator(c: char) -> bool {
    matches!(c, '-' | '/') || c.is_numeric()
}

/// The path component of `url`, for the absolute http(s) URLs job sites produce: the part after the
/// authority, cut at the first `?` or `#`. A URL without `://` is taken whole
/// up to `?`/`#` (a bare `scheme:` form never occurs in job links).
fn url_path(url: &str) -> &str {
    let path_src = match url.split_once("://") {
        // Absolute URL: the path starts at the first '/' after the authority;
        // without one there is no path at all.
        Some((_, after)) => match after.find('/') {
            Some(i) => &after[i..],
            None => return "",
        },
        // Scheme-less string: the whole string is the path.
        None => url,
    };
    let cut = path_src.find(['?', '#']).unwrap_or(path_src.len());
    &path_src[..cut]
}

/// Compile one of the crate's constant regex patterns (cached by callers in
/// `LazyLock` statics). The patterns are compile-time constants, so a failure
/// is a bug in this crate, not a runtime condition.
#[allow(clippy::expect_used)]
pub(crate) fn compile(pattern: &str) -> Regex {
    Regex::new(pattern).expect("jf-core regex patterns are constant and valid")
}

#[cfg(test)]
mod tests {
    // Test panics are fine here; the workspace denies `unwrap`/`expect` in
    // library code only.
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// The spec §6.1 example: `vadovė` ↔ `vadov` — diacritics and case vanish,
    /// and the shorter term still matches from the start of the word.
    #[test]
    fn norm_strips_diacritics_and_lowercases() {
        assert_eq!(norm("Vadovė"), "vadove");
        assert_eq!(norm("VADOVĖS"), "vadoves");
        assert!(norm("Vadovė").starts_with(&norm("vadov")));
        // Manually decomposed input normalises the same as precomposed:
        // ė (U+0117) is e + combining dot above (U+0307).
        assert_eq!(norm("vadovė"), norm("vadove\u{0307}"));
        // Other Lithuanian marks: į (ogonek), ū/ė (macron/dot), š/ž/č (caron).
        assert_eq!(norm("įmonė"), "imone");
        assert_eq!(norm("Derėjo"), "derejo");
        // Idempotent: normalising an already-normalised string is a no-op.
        let once = norm("Vadovės, į Monas!");
        assert_eq!(norm(&once), once);
    }

    /// Cyrillic: `ё` → `е` and `й` → `и` (both decompose into letter + mark);
    /// Ukrainian `і` (U+0456) has no decomposition and survives untouched.
    #[test]
    fn norm_handles_cyrillic() {
        assert_eq!(norm("Ёлка"), "елка");
        assert_eq!(norm("ЁЛКА"), "елка");
        assert_eq!(norm("Йога"), "иога");
        assert_eq!(norm("іспанія"), "іспанія");
    }

    /// Only marks are stripped: digits, punctuation, spaces and symbols survive;
    /// empty input stays empty.
    #[test]
    fn norm_keeps_everything_else() {
        assert_eq!(norm(""), "");
        assert_eq!(norm("A/B, 12 000 €!"), "a/b, 12 000 €!");
        // İ (U+0130): NFKD gives I + dot-above; the mark is stripped before
        // lowercasing, so the result is a plain `i`.
        assert_eq!(norm("\u{0130}stanbul"), "istanbul");
    }

    /// Spec §6.1: a term matches from the start of a word; longer terms may be
    /// a prefix of a word, multi-word/hyphenated terms match literally.
    #[test]
    fn has_term_matches_at_word_start() {
        assert!(has_term("sla", "sla"));
        assert!(has_term("sla", "SLA process"));
        assert!(has_term("rust", "experienced rust developer"));
        assert!(!has_term("rust", "experiencerust")); // embedded, not at a word start
        assert!(!has_term("dev", "developer")); // ≤3 chars → whole word only
        assert!(has_term("cloud", "clouds")); // >3 chars → prefix of a word is fine
        assert!(has_term("user support", "User support team lead"));
        assert!(has_term("first-call", "experience with first-call support"));
        assert!(!has_term("user support", "usersupport"));
    }

    /// The plan's example: `sla` ≠ `slack` — short terms need the whole word.
    #[test]
    fn has_term_short_terms_need_whole_word() {
        assert!(!has_term("sla", "slack"));
        assert!(has_term("sla", "sla"));
        assert!(has_term("sla", "sla, slack")); // punctuation after → still whole word
        assert!(!has_term("sla", "1sla")); // digit before → not a word start
        assert!(has_term("sla", "sla team"));
        assert!(has_term("it", "it department"));
        assert!(!has_term("it", "kit"));
    }

    /// Both sides go through [`norm`]: diacritics and case vanish before
    /// matching, so LT and Cyrillic terms behave like their plain forms.
    #[test]
    fn has_term_normalises_both_sides() {
        assert!(has_term("vadov", "Vadovė")); // the spec §6.1 example
        assert!(has_term("Vadov", "VADOVĖS"));
        assert!(has_term("vadov", "vadove\u{0307}")); // decomposed input
        assert!(has_term("елка", "ЁЛКА")); // ё → е, case folded
        assert!(has_term("Ёлка", "елка")); // the term side too
    }

    /// Empty term: matches only when the
    /// text has a word boundary — i.e. at least one word character.
    #[test]
    fn has_term_with_empty_term() {
        assert!(!has_term("", ""));
        assert!(!has_term("", "---"));
        assert!(has_term("", "a"));
        assert!(has_term("", "a b"));
    }

    /// The CV rule's extra left block (spec §6.1, task 1.2.3): a term preceded by `.`, `+` or `#`
    /// is glued to the token before it and does not match — while the job rule
    /// accepts the same position. The empty term keeps the `\b`+`\b` quirk.
    #[test]
    fn has_term_cv_blocks_glued_terms() {
        assert!(!has_term_cv("net", ".net developer")); // dot glue
        assert!(has_term("net", ".net developer")); // the job rule allows it
        assert!(!has_term_cv("android", "ios+android")); // plus glue
        assert!(has_term("android", "ios+android"));
        assert!(!has_term_cv("net", "asp.net")); // letter glue (blocks both)
        assert!(!has_term_cv("c", "1c")); // digit = word char
        assert!(has_term_cv("c", "objective-c")); // hyphen is not glue
        assert!(!has_term_cv("rust", "experiencerust")); // word glue, both rules
        assert!(has_term_cv("", "a")); // empty-term quirk, unchanged
        assert!(!has_term_cv("", "---"));
    }

    /// C-family taxonomy terms (`c#`, `.net`, `c++`): the
    /// block is on the LEFT only — a term at the start of `c#` matches, and the
    /// whole-word tail looks only at the char after the term.
    #[test]
    fn has_term_cv_c_family_edge_cases() {
        assert!(has_term_cv("c", "c# developer"));
        assert!(has_term_cv("c", "c++ developer"));
        assert!(has_term_cv("c#", "c# developer"));
        assert!(has_term_cv(".net", "c# .net developer"));
        assert!(!has_term_cv(".net", "asp.net developer")); // preceded by a letter
        assert!(!has_term_cv("sla", "i-slack")); // whole-word tail still applies
    }

    /// Both sides normalise in the CV rule too.
    #[test]
    fn has_term_cv_normalises_both_sides() {
        assert!(has_term_cv("vadov", "Vadovė"));
        assert!(has_term_cv("Vadov", "VADOVĖS"));
        assert!(has_term_cv("елка", "ЁЛКА"));
    }

    /// Slug words feed the title fallback and the match text `title + slug`:
    /// path separators and digit runs become spaces, dots
    /// and letters survive, case is preserved for [`norm`] later.
    #[test]
    fn slug_words_splits_path_separators_and_digits() {
        assert_eq!(
            slug_words("https://www.cvbankas.lt/it-specialistas/123456/"),
            "it specialistas"
        );
        assert_eq!(
            slug_words("https://www.cvmarket.lt/vilnius-vadovas-2024-123456"),
            "vilnius vadovas"
        );
        assert_eq!(
            slug_words("https://www.cvonline.lt/lt/vacancy/123/company-slug/"),
            "lt vacancy company slug"
        );
        assert_eq!(slug_words("https://cv.lt/jobs?keyword=rust"), "jobs"); // query cut
        assert_eq!(slug_words("https://cv.lt/jobs#top"), "jobs"); // fragment cut
        assert_eq!(slug_words("https://x.lt/joboffers.php?keyword=x"), "joboffers.php"); // dots survive
    }

    /// Empty or absent paths yield ""; a scheme-less string is taken whole;
    /// Unicode digit runs split like ASCII ones.
    #[test]
    fn slug_words_edge_cases() {
        assert_eq!(slug_words("https://cv.lt/"), "");
        assert_eq!(slug_words("https://cv.lt"), "");
        assert_eq!(slug_words(""), "");
        assert_eq!(slug_words("www.cvbankas.lt/vadovas/"), "www.cvbankas.lt vadovas");
        assert_eq!(slug_words("https://x.lt/a\u{0661}\u{0662}\u{0663}b"), "a b");
    }

    #[test]
    fn find_term_cv_positions() {
        let t = norm("German basic; Germany, c# and .net");
        assert_eq!(find_term_cv("german", &t), vec![0, 14]);
        assert_eq!(find_term_cv("net", &t), Vec::<usize>::new());
        assert_eq!(find_term_cv("c#", &t), vec![23]);
        assert!(find_term_cv("", &t).is_empty());
    }
}
