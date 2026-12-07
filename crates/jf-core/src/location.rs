//! Location scoring (spec §6.4): remote-EU eligibility from Lithuania (plan
//! task 1.5.1).
//!
//! Pure functions only — no I/O, no clock.

use crate::text::{compile, norm};
use regex::Regex;
use std::sync::LazyLock;

/// Score for an unstated location: empty, `?` or just "remote".
const UNSTATED_SCORE: f64 = 0.6;

/// Score for an explicit Lithuania/Baltic or Europe/EU location.
const EU_SCORE: f64 = 1.0;

/// Score for worldwide jobs and European time zones.
const WORLDWIDE_SCORE: f64 = 0.8;

/// Lithuania or the Baltics ("lithuania", "lietuva", "baltic states", …).
static LITHUANIA: LazyLock<Regex> = LazyLock::new(|| compile(r"lithuan|lietuv|baltic"));

/// Europe as a whole: "Europe", "EMEA", "EEA", "EU", "European Union".
static EUROPE: LazyLock<Regex> = LazyLock::new(|| compile(r"europe|emea|\beea\b|\beu\b|european union"));

/// Anywhere: "worldwide", "anywhere", "global", "world".
static WORLDWIDE: LazyLock<Regex> = LazyLock::new(|| compile(r"worldwide|anywhere|global|\bworld\b"));

/// European time zones: CET/CEST/EET/EEST, or UTC/GMT +0 … +3.
static EU_TIMEZONE: LazyLock<Regex> = LazyLock::new(|| compile(r"\b(cet|cest|eet|eest)\b|(utc|gmt)\s*\+\s*[0-3]\b"));

/// Can a remote job with this location text be done from Lithuania? (spec
/// §6.4, task 1.5.1; the old app's `eu_eligibility`.)
///
/// The text is normalised (lowercase, no diacritics) and checked in order:
/// empty / `?` / `remote` → 0.6; Lithuania / Lietuva / Baltic → 1.0;
/// Europe / EMEA / EEA / EU → 1.0; worldwide / anywhere / global / world →
/// 0.8; CET/CEST/EET/EEST or UTC/GMT +0…+3 → 0.8. Anything else → `None`:
/// not eligible (the engine hides it as "remote only for: …" under
/// `strict_eu_eligibility`, else scores it 0.2).
pub fn eu_eligibility(geo: &str) -> Option<f64> {
    let g = norm(geo);
    let g = g.trim();
    if g.is_empty() || g == "?" || g == "remote" {
        return Some(UNSTATED_SCORE);
    }
    if LITHUANIA.is_match(g) || EUROPE.is_match(g) {
        return Some(EU_SCORE);
    }
    if WORLDWIDE.is_match(g) || EU_TIMEZONE.is_match(g) {
        return Some(WORLDWIDE_SCORE);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The plan / old-suite cases.
    #[test]
    fn eu_eligibility_spec_cases() {
        assert_eq!(eu_eligibility("Europe"), Some(1.0));
        assert_eq!(eu_eligibility("Lithuania"), Some(1.0));
        assert_eq!(eu_eligibility("Worldwide"), Some(0.8));
        assert_eq!(eu_eligibility("United States"), None);
        assert_eq!(eu_eligibility("UTC+2"), Some(0.8));
        assert_eq!(eu_eligibility(""), Some(0.6));
    }

    /// Unstated locations: whitespace, `?`, "Remote" in any case → 0.6;
    /// "remote" with anything else is judged by the rest.
    #[test]
    fn eu_eligibility_unstated() {
        for g in ["   ", " ? ", "Remote", "REMOTE "] {
            assert_eq!(eu_eligibility(g), Some(0.6), "{g:?}");
        }
        assert_eq!(eu_eligibility("Remote - Europe"), Some(1.0));
        assert_eq!(eu_eligibility("Remote (US only)"), None);
    }

    /// Lithuania/Baltic and Europe variants, with diacritics and case.
    #[test]
    fn eu_eligibility_regions() {
        for g in ["Lietuva", "Vilnius, Lietuvoje", "Baltic states", "LITHUANIAN"] {
            assert_eq!(eu_eligibility(g), Some(1.0), "{g:?}");
        }
        for g in ["EMEA", "EEA only", "EU", "Remote, European Union", "Europe (CET ±2h)"] {
            assert_eq!(eu_eligibility(g), Some(1.0), "{g:?}");
        }
        for g in ["Anywhere", "Global", "Work from the world"] {
            assert_eq!(eu_eligibility(g), Some(0.8), "{g:?}");
        }
        // Whole-word guards: "eu"/"eea"/"world" inside other words don't count.
        for g in ["Neuilly", "Deeat", "Worldline HQ, Paris"] {
            assert_eq!(eu_eligibility(g), None, "{g:?}");
        }
    }

    /// Time zones: CET/CEST/EET/EEST and UTC/GMT +0…+3 only.
    #[test]
    fn eu_eligibility_timezones() {
        for g in ["CET", "cest", "EET +/- 2h", "EEST", "UTC+0", "GMT + 3", "utc+1:00"] {
            assert_eq!(eu_eligibility(g), Some(0.8), "{g:?}");
        }
        for g in ["UTC+4", "UTC+10", "GMT-5", "UTC", "PST", "Americas"] {
            assert_eq!(eu_eligibility(g), None, "{g:?}");
        }
    }
}
