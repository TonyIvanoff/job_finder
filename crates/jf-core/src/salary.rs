//! Salary parsing (spec §6.3): from free text (plan task 1.4.1) and from
//! job-board API fields (task 1.4.2).
//!
//! Pure functions only — no I/O, no clock — so salary parsing behaves
//! identically on every OS. Regexes are compiled once and cached in `LazyLock`
//! statics, mirroring the old app's module-level `re.compile`.

use crate::text::norm;
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

// ---- patterns (constant strings, compiled once below) -----------------------

/// The old app's `SAL_PRE`: a `€` prefix, then a number, then an optional
/// `-`/`–` range with a second number.
const SAL_PRE_RE: &str = r"€\s*(\d[\d\s]{2,7})(?:\s*[-–]\s*€?\s*(\d[\d\s]{2,7}))?";

/// The old app's `SAL_SUF`: a number (with optional range), then a `€`/`eur`
/// suffix. Case-insensitive, like the old `re.I`.
const SAL_SUF_RE: &str = r"(?i)(\d[\d\s]{2,6})\s*(?:[-–]\s*(\d[\d\s]{2,6}))?\s*(?:€|eur)";

/// Thousands separators: a digit, then `.`/`,`, then exactly 3 digits — the
/// separator is dropped.
const THOUSANDS_RE: &str = r"(\d)[.,](\d{3})";

/// Two-digit decimals at a word boundary: a digit, then `.`/`,`, then 2
/// digits — the separator and the 2 digits are dropped, keeping only the
/// first digit.
const DECIMALS_RE: &str = r"(\d)[.,]\d{2}\b";

/// Net-salary keywords: "atskaičius", "į rankas", "neto", "net", "after tax".
const NET_KEYWORDS_RE: &str = r"atskaicius|i rankas|\bneto\b|\bnet\b|after tax";

/// Year-period keywords: "/yr", "/year", "per year", "metin".
const YEAR_PERIOD_RE: &str = r"/\s*(yr|year)|per year|metin";

/// Hour-period keywords: "/h", "/val", "per hour", "valand".
const HOUR_PERIOD_RE: &str = r"/\s*(h|val)|per hour|valand";

/// "neatskaičius" (not net) blocks the net detection, like the old code.
const NOT_NET: &str = "neatskaic";

// ---- cached regexes -------------------------------------------------------

/// Compile a constant regex. The patterns are constant strings, so a
/// compilation failure is a bug in this module, not recoverable at runtime.
#[allow(clippy::expect_used)]
fn compile(pattern: &str) -> Regex {
    Regex::new(pattern).expect("salary regex patterns are constant and valid")
}

// The old app compiles each pattern once at module load. Mirror that with
// `LazyLock` statics so the compile cost is paid at most once.

/// Cached `€`-prefix salary pattern (`SAL_PRE_RE`).
static SAL_PRE: LazyLock<Regex> = LazyLock::new(|| compile(SAL_PRE_RE));
/// Cached suffix salary pattern (`SAL_SUF_RE`).
static SAL_SUF: LazyLock<Regex> = LazyLock::new(|| compile(SAL_SUF_RE));
/// Cached thousands-separator pattern (`THOUSANDS_RE`).
static THOUSANDS: LazyLock<Regex> = LazyLock::new(|| compile(THOUSANDS_RE));
/// Cached two-digit-decimals pattern (`DECIMALS_RE`).
static DECIMALS: LazyLock<Regex> = LazyLock::new(|| compile(DECIMALS_RE));
/// Cached net-salary keyword pattern (`NET_KEYWORDS_RE`).
static NET_KEYWORDS: LazyLock<Regex> = LazyLock::new(|| compile(NET_KEYWORDS_RE));
/// Cached year-period keyword pattern (`YEAR_PERIOD_RE`).
static YEAR_PERIOD: LazyLock<Regex> = LazyLock::new(|| compile(YEAR_PERIOD_RE));
/// Cached hour-period keyword pattern (`HOUR_PERIOD_RE`).
static HOUR_PERIOD: LazyLock<Regex> = LazyLock::new(|| compile(HOUR_PERIOD_RE));

// ---- public types ---------------------------------------------------------

/// A parsed salary: range, net/gross flag, period, and optional currency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawSalary {
    pub lo: u32,
    pub hi: u32,
    pub net: bool,
    pub period: SalaryPeriod,
    pub currency: Option<String>,
}

/// The period a salary is expressed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SalaryPeriod {
    Month,
    Year,
    Hour,
}

// ---- parsing ----------------------------------------------------------------

/// Parse a salary from text (spec §6.3, task 1.4.1): ranges, `Nuo`, thousands
/// separators (`.`, `,`, space), decimals dropped, ±80-char context for net
/// (and not "neatskaičius") and period.
///
/// Returns `None` if no salary is found. The returned [`RawSalary`] has
/// `currency: None` — text-parsed matches are always `€`/`eur` tokens, and the
/// old app's `to_monthly_gross` defaults to EUR when the currency is absent.
pub fn parse_salary(text: &str) -> Option<RawSalary> {
    // Preprocess: drop thousands separators, then drop two-digit decimals.
    let t = THOUSANDS.replace_all(text, "$1$2");
    let t = DECIMALS.replace_all(&t, "$1");

    // Search SAL_PRE first, then SAL_SUF (the old code's `or` semantics).
    let m = SAL_PRE.captures(&t).or_else(|| SAL_SUF.captures(&t))?;

    // Extract the numbers: strip whitespace, parse as u32.
    let lo = m.get(1).and_then(|g| parse_number(g.as_str()))?;
    let hi = m.get(2).and_then(|g| parse_number(g.as_str())).unwrap_or(lo);

    // ±80-char context window around the match, then normalise.
    let (ctx_start, ctx_end) = m.get(0).map(|g| (g.start(), g.end())).unwrap_or((0, 0));
    let ctx = context_window(&t, ctx_start, ctx_end);
    let ctx = norm(&ctx);

    // Net detection: "neatskaic" blocks, then check for net keywords.
    let net = !ctx.contains(NOT_NET) && NET_KEYWORDS.is_match(&ctx);

    // Period detection: year → hour → month (the old code's precedence).
    let period = if YEAR_PERIOD.is_match(&ctx) {
        SalaryPeriod::Year
    } else if HOUR_PERIOD.is_match(&ctx) {
        SalaryPeriod::Hour
    } else {
        SalaryPeriod::Month
    };

    Some(RawSalary {
        lo,
        hi,
        net,
        period,
        currency: None,
    })
}

// ---- API salaries -----------------------------------------------------------

/// A "monthly" amount above this is really yearly (spec §6.3: "period guessed
/// as year if > 15 000").
const YEARLY_GUESS_ABOVE: f64 = 15_000.0;

/// Currency assumed when an API gives none (spec §6.3: "default USD").
const DEFAULT_API_CURRENCY: &str = "USD";

/// Read a salary amount from an API JSON field (the old app's `_num`).
///
/// Numbers are taken as-is; strings have `,` removed (`"50,000"`) and are
/// parsed as decimals. Only finite values above zero count — zero, negatives,
/// `null`, booleans, unparseable strings, NaN and infinity all give `None`.
pub fn api_number(v: &Value) -> Option<f64> {
    let n = match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.replace(',', "").trim().parse::<f64>().ok(),
        _ => None,
    }?;
    (n.is_finite() && n > 0.0).then_some(n)
}

/// Build a salary from API fields (spec §6.3, task 1.4.2; the old app's
/// `mk_sal`).
///
/// `min`/`max` are raw JSON values read with [`api_number`]. A missing bound
/// copies the other one; both missing → `None`. Period: contains "hour" →
/// hour, contains "month" → month, any other non-empty text → year; no period
/// → year if the low bound is above 15 000, else month. Currency defaults to
/// USD when absent or empty. API salaries are always gross (`net: false`).
/// Amounts are truncated to whole units.
pub fn from_api(min: &Value, max: &Value, period: Option<&str>, currency: Option<&str>) -> Option<RawSalary> {
    let (lo, hi) = match (api_number(min), api_number(max)) {
        (None, None) => return None,
        (lo, hi) => (lo.or(hi)?, hi.or(lo)?),
    };

    let p = period.unwrap_or("").to_lowercase();
    let period = if p.contains("hour") {
        SalaryPeriod::Hour
    } else if p.contains("month") {
        SalaryPeriod::Month
    } else if !p.is_empty() || lo > YEARLY_GUESS_ABOVE {
        SalaryPeriod::Year
    } else {
        SalaryPeriod::Month
    };

    let currency = match currency {
        Some(c) if !c.is_empty() => c,
        _ => DEFAULT_API_CURRENCY,
    };

    Some(RawSalary {
        lo: to_whole(lo),
        hi: to_whole(hi),
        net: false,
        period,
        currency: Some(currency.to_string()),
    })
}

/// Truncate a positive finite amount to whole units, saturating at `u32::MAX`
/// (the old `int(x)`; absurd amounts are rejected later by the 300–60 000
/// monthly range check).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn to_whole(x: f64) -> u32 {
    x as u32
}

/// Remove whitespace and parse as u32 (the old code's `int(re.sub(r"\s", "", …))`).
fn parse_number(s: &str) -> Option<u32> {
    let digits: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    digits.parse().ok()
}

/// The ±80-char context window around a match (the old code's
/// `t[max(0, m.start() - 80): m.end() + 80]`), then normalised.
///
/// Python slices by character; the regex crate gives BYTE offsets. Convert via
/// character counting, clamp, and reconstruct.
fn context_window(text: &str, match_start: usize, match_end: usize) -> String {
    // Convert byte offsets to character offsets.
    let char_start = byte_to_char(text, match_start);
    let char_end = byte_to_char(text, match_end);
    let total_chars = text.chars().count();

    // Apply ±80 character window, clamped.
    let win_start = char_start.saturating_sub(80);
    let win_end = (char_end + 80).min(total_chars);

    // Convert character offsets back to byte offsets for slicing.
    let byte_start = char_to_byte(text, win_start);
    let byte_end = char_to_byte(text, win_end);

    text[byte_start..byte_end].to_string()
}

/// Convert a byte offset to a character offset.
fn byte_to_char(text: &str, byte_offset: usize) -> usize {
    text[..byte_offset].chars().count()
}

/// Convert a character offset to a byte offset.
fn char_to_byte(text: &str, char_offset: usize) -> usize {
    text.char_indices()
        .nth(char_offset)
        .map(|(i, _)| i)
        .unwrap_or(text.len())
}

#[cfg(test)]
mod tests {
    // Test panics are fine here; the workspace denies `unwrap`/`expect` in
    // library code only.
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// The spec §6.3 examples and the old test cases.
    #[test]
    fn parse_salary_formats() {
        // "4 200 - 5 500 €/mėn." → 4200–5500
        let sal = parse_salary("4 200 - 5 500 €/mėn.").expect("salary");
        assert_eq!(sal.lo, 4200);
        assert_eq!(sal.hi, 5500);

        // "€4,000 - €5,500" → 4000–5500
        let sal = parse_salary("€4,000 - €5,500").expect("salary");
        assert_eq!(sal.lo, 4000);
        assert_eq!(sal.hi, 5500);

        // "Nuo 2500 EUR" → 2500/2500
        let sal = parse_salary("Nuo 2500 EUR").expect("salary");
        assert_eq!(sal.lo, 2500);
        assert_eq!(sal.hi, 2500);

        // "no salary here" → None
        assert!(parse_salary("no salary here").is_none());
    }

    /// Net-salary detection: "į rankas" (into hand) → net=true;
    /// "neatskaičius" (not net) blocks it.
    #[test]
    fn parse_salary_net_detection() {
        let sal = parse_salary("2000 - 2600 € į rankas").expect("salary");
        assert!(sal.net, "\"į rankas\" should trigger net=true");

        let sal = parse_salary("2000 - 2600 € neatskaičius").expect("salary");
        assert!(!sal.net, "\"neatskaičius\" should block net=true");
    }

    /// Period detection: "per year" → year, "per hour" → hour, else month.
    #[test]
    fn parse_salary_period_detection() {
        let sal = parse_salary("60000 EUR per year").expect("salary");
        assert_eq!(sal.period, SalaryPeriod::Year);

        let sal = parse_salary("50 EUR per hour").expect("salary");
        assert_eq!(sal.period, SalaryPeriod::Hour);

        let sal = parse_salary("5000 EUR").expect("salary");
        assert_eq!(sal.period, SalaryPeriod::Month);
    }

    /// Thousands separators: `.`, `,`, space are all handled.
    #[test]
    fn parse_salary_thousands_separators() {
        // Comma as thousands separator.
        let sal = parse_salary("4,000 EUR").expect("salary");
        assert_eq!(sal.lo, 4000);

        // Period as thousands separator.
        let sal = parse_salary("4.000 EUR").expect("salary");
        assert_eq!(sal.lo, 4000);

        // Space as thousands separator.
        let sal = parse_salary("4 000 EUR").expect("salary");
        assert_eq!(sal.lo, 4000);
    }

    /// Decimals are dropped: the two digits after the separator are removed,
    /// keeping only the integer part (the old code's behavior).
    #[test]
    fn parse_salary_decimals_dropped() {
        // "12,50" → "12" (decimal part dropped).
        let sal = parse_salary("12,50 EUR").expect("salary");
        assert_eq!(sal.lo, 12);

        // "100.00" → "100".
        let sal = parse_salary("100.00 EUR").expect("salary");
        assert_eq!(sal.lo, 100);

        // A single digit left after stripping (e.g. "4,00" → "4") is too short
        // for SAL_SUF's `\d[\d\s]{2,6}` (needs ≥3 digit/space chars), so no
        // salary is found — the old code's behavior.
        assert!(parse_salary("4,00 EUR").is_none());
    }

    /// Range with optional second number: if the second number is absent, hi=lo.
    #[test]
    fn parse_salary_range_default() {
        // Single number: hi = lo.
        let sal = parse_salary("5000 EUR").expect("salary");
        assert_eq!(sal.lo, 5000);
        assert_eq!(sal.hi, 5000);

        // Range: hi is the second number.
        let sal = parse_salary("4000 - 5000 EUR").expect("salary");
        assert_eq!(sal.lo, 4000);
        assert_eq!(sal.hi, 5000);
    }

    /// En dash (–) is accepted as a range separator, like the old code.
    #[test]
    fn parse_salary_en_dash() {
        let sal = parse_salary("4000 – 5000 EUR").expect("salary");
        assert_eq!(sal.lo, 4000);
        assert_eq!(sal.hi, 5000);
    }

    /// Case-insensitive matching for "eur" (the old code's `re.I`).
    #[test]
    fn parse_salary_case_insensitive() {
        for input in ["5000 eur", "5000 EUR", "5000 Eur"] {
            let sal = parse_salary(input).expect("salary");
            assert_eq!(sal.lo, 5000);
        }
    }

    /// Empty / whitespace-only input → None.
    #[test]
    fn parse_salary_empty_input() {
        assert!(parse_salary("").is_none());
        assert!(parse_salary("   ").is_none());
    }

    /// Currency is always None for text-parsed salaries.
    #[test]
    fn parse_salary_currency_none() {
        let sal = parse_salary("5000 EUR").expect("salary");
        assert_eq!(sal.currency, None);
    }

    /// The "4,000,000" quirk: THOUSANDS only strips the first separator (the
    /// scan resumes at the second comma, not a digit), leaving "4000,000".
    /// SAL_SUF's number part `[\d\s]` excludes commas, so it cannot span the
    /// separator and instead matches the digits after it → lo=0.
    #[test]
    fn parse_salary_double_separator_quirk() {
        // "4,000,000" → THOUSANDS → "4000,000"; SAL_SUF matches "000 EUR".
        let sal = parse_salary("4,000,000 EUR").expect("salary");
        assert_eq!(sal.lo, 0);
    }

    use serde_json::json;

    /// `api_number`: numbers and numeric strings (commas removed); zero,
    /// negatives, null, bools, garbage and non-finite values give `None`.
    #[test]
    fn api_number_reads_positive_amounts() {
        assert_eq!(api_number(&json!(5000)), Some(5000.0));
        assert_eq!(api_number(&json!(4500.75)), Some(4500.75));
        assert_eq!(api_number(&json!("50,000")), Some(50_000.0));
        assert_eq!(api_number(&json!(" 1200.5 ")), Some(1200.5));
        for v in [
            json!(0),
            json!(-100),
            json!("0"),
            json!(null),
            json!(true),
            json!(""),
            json!("competitive"),
            json!("NaN"),
            json!("inf"),
            json!([1000]),
        ] {
            assert_eq!(api_number(&v), None, "{v}");
        }
    }

    /// `from_api`: bounds, defaults, period rules and currency (spec §6.3).
    #[test]
    fn from_api_bounds_period_and_currency() {
        // Both bounds, explicit period and currency.
        let s = from_api(&json!(3000), &json!(4000), Some("Monthly"), Some("EUR")).expect("salary");
        assert_eq!(
            s,
            RawSalary {
                lo: 3000,
                hi: 4000,
                net: false,
                period: SalaryPeriod::Month,
                currency: Some("EUR".into()),
            }
        );

        // Currency defaults to USD (absent or empty).
        let s = from_api(&json!(3000), &json!(4000), None, None).expect("salary");
        assert_eq!(s.currency.as_deref(), Some("USD"));
        let s = from_api(&json!(3000), &json!(4000), None, Some("")).expect("salary");
        assert_eq!(s.currency.as_deref(), Some("USD"));

        // A missing bound copies the other; both missing → None.
        let s = from_api(&json!(null), &json!(5000), None, None).expect("salary");
        assert_eq!((s.lo, s.hi), (5000, 5000));
        let s = from_api(&json!("4,200"), &json!(0), None, None).expect("salary");
        assert_eq!((s.lo, s.hi), (4200, 4200));
        assert!(from_api(&json!(null), &json!(null), Some("year"), Some("EUR")).is_none());
        assert!(from_api(&json!(0), &json!("n/a"), None, None).is_none());

        // No period: year only when lo > 15 000 (exactly 15 000 stays month).
        let year = from_api(&json!(60_000), &json!(80_000), None, None).expect("salary");
        assert_eq!(year.period, SalaryPeriod::Year);
        let edge = from_api(&json!(15_000), &json!(90_000), None, None).expect("salary");
        assert_eq!(edge.period, SalaryPeriod::Month);
        let empty = from_api(&json!(20_000), &json!(0), Some(""), None).expect("salary");
        assert_eq!(empty.period, SalaryPeriod::Year);

        // Explicit periods: "hour" beats "month"; any other text means year,
        // even for small amounts.
        let p = |period| {
            from_api(&json!(50), &json!(60), Some(period), None)
                .expect("salary")
                .period
        };
        assert_eq!(p("per HOUR"), SalaryPeriod::Hour);
        assert_eq!(p("hourly or monthly"), SalaryPeriod::Hour);
        assert_eq!(p("month"), SalaryPeriod::Month);
        assert_eq!(p("annual"), SalaryPeriod::Year);
        assert_eq!(p("week"), SalaryPeriod::Year);

        // Amounts are truncated to whole units.
        let s = from_api(&json!(25.9), &json!(30.5), Some("hour"), None).expect("salary");
        assert_eq!((s.lo, s.hi), (25, 30));
    }
}
