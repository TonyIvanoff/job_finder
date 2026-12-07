//! Text normalisation and term matching (spec §6.1, plan tasks 1.2.1–1.2.4).
//!
//! Pure functions only — no I/O, no clock — so matching behaves identically on
//! every OS (CLAUDE.md "Code").

use unicode_normalization::{UnicodeNormalization, char::canonical_combining_class};

/// Normalise text for matching (spec §6.1, task 1.2.1): Unicode **NFKD**
/// decomposition, **strip combining marks** (diacritics), **lowercase** — so
/// `Vadovė` normalises to a form where `vadov` matches from the start of a
/// word (`vadove`).
///
/// An exact mirror of the old app's `norm` (Python `unicodedata`): NFKD →
/// drop every character with a non-zero canonical combining class → `.lower()`,
/// in that order. `unicode-normalization`'s `char::canonical_combining_class`
/// is the same UCD table Python reads, so no approximation is needed; every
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
/// practical LT/EN/RU subset of Python/regex `\w`. Combining marks never
/// reach this check: [`norm`] already stripped them from both sides.
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Term match (spec §6.1, plan task 1.2.2): the term matches **from the start
/// of a word**; terms of **≤3 chars must match a whole word** (`sla` ≠
/// `slack`). Both sides are normalised with [`norm`] first, so `vadov` matches
/// `Vadovė`. The old app normalised at the call sites (`has(norm(t), text)`,
/// jobscan.py `has`); normalising here keeps the function self-contained, and
/// [`norm`] is idempotent, so a hot loop may pre-normalise the text once and
/// still pass it in.
///
/// Boundary rules are explicit char checks, not regex (CLAUDE.md: the `regex`
/// crate has no look-behind — the same infrastructure serves [`has_term_cv`]).
/// "Word start" = position 0 or a non-word char before; "whole word" = end of
/// text or a non-word char after. Empty term: matches only when the text
/// contains a word character — the old app's `\b` + `\b` pattern quirk.
pub fn has_term(term: &str, text: &str) -> bool {
    match_term(term, text, false)
}

/// CV-text term match (spec §6.1, plan task 1.2.3): [`has_term`] **plus** the
/// char before the term must not be `+`, `#` or `.` either — the old app's
/// cvparse.py `has` look-behind `(?<![\w+#.])`. Glued tokens therefore never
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
    let whole_word = term.chars().count() <= 3;
    text.char_indices().any(|(i, _)| {
        if !text[i..].starts_with(term.as_str()) {
            return false;
        }
        let free_before = match text[..i].chars().next_back() {
            None => true,
            Some(c) => !(is_word_char(c) || cv && cv_glue(c)),
        };
        let word_end = !whole_word || text[i + term.len()..].chars().next().is_none_or(|c| !is_word_char(c));
        free_before && word_end
    })
}

/// The CV rule's extra left-glue characters (spec §6.1, task 1.2.3): `+`, `#`,
/// `.` — the old cvparse.py look-behind `(?<![\w+#.])` excludes these on top
/// of word chars. Its `\w` class includes digits and `_`, broader than the
/// spec's "letter, `+`, `#` or `.`"; the old code is the reference (plan
/// task 1.2.3).
fn cv_glue(c: char) -> bool {
    matches!(c, '+' | '#' | '.')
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

    /// Empty term: the old app's `\b` + `\b` pattern only matched when the
    /// text had a word boundary — i.e. at least one word character.
    #[test]
    fn has_term_with_empty_term() {
        assert!(!has_term("", ""));
        assert!(!has_term("", "---"));
        assert!(has_term("", "a"));
        assert!(has_term("", "a b"));
    }

    /// The CV rule's extra left block (spec §6.1, task 1.2.3; old cvparse.py
    /// `has` look-behind `(?<![\w+#.])`): a term preceded by `.`, `+` or `#`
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

    /// The C-family taxonomy terms of the old app (`c#`, `.net`, `c++`): the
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

    /// Both sides normalise in the CV rule too — the old callers did
    /// `has(norm(t), tn)` at the call site.
    #[test]
    fn has_term_cv_normalises_both_sides() {
        assert!(has_term_cv("vadov", "Vadovė"));
        assert!(has_term_cv("Vadov", "VADOVĖS"));
        assert!(has_term_cv("елка", "ЁЛКА"));
    }
}
