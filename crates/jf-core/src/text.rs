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
}
