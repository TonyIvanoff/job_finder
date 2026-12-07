//! Salary parsing (spec §6.3): from free text (plan task 1.4.1) and from
//! job-board API fields (task 1.4.2), then converted to monthly gross EUR
//! (task 1.4.3), filtered and scored (task 1.4.4).
//!
//! Pure functions only — no I/O, no clock — so salary parsing behaves
//! identically on every OS. Regexes are compiled once and cached in `LazyLock`
//! statics, mirroring the old app's module-level `re.compile`.

use crate::config::{Config, SalaryConfig};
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

/// A "monthly" amount above this is really yearly (spec §6.3: API "period
/// guessed as year if > 15 000"; conversion: "'monthly' > 15 000 treated as
/// yearly").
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

// ---- monthly gross EUR ------------------------------------------------------

/// Lowest believable monthly gross salary in EUR (spec §6.3: "accept only
/// 300–60 000 €/month").
const MIN_MONTHLY_EUR: f64 = 300.0;

/// Highest believable monthly gross salary in EUR (see [`MIN_MONTHLY_EUR`]).
const MAX_MONTHLY_EUR: f64 = 60_000.0;

/// Working hours in a month, for hourly rates (spec §6.3: "hour ×168").
const HOURS_PER_MONTH: f64 = 168.0;

/// A salary converted to monthly gross EUR (spec §6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonthlyGross {
    /// Low bound, whole EUR per month, gross.
    pub lo: u32,
    /// High bound, whole EUR per month, gross; never below `lo`.
    pub hi: u32,
    /// The source amount was net and has been converted with
    /// `salary.net_to_gross` (the UI marks it with "≈").
    pub net: bool,
}

/// Convert a parsed salary to monthly gross EUR (spec §6.3, task 1.4.3; the
/// old app's `to_monthly_gross`).
///
/// Steps, in the old app's order:
/// 1. Currency (absent → EUR, matched case-insensitively) through
///    `cfg.fx_to_eur`; an unknown currency gives `None`.
/// 2. Year ÷ 12, hour × 168. A "monthly" amount still above 15 000 **after**
///    FX is treated as yearly.
/// 3. Net amounts × `cfg.salary.net_to_gross`.
/// 4. Only a low bound within 300–60 000 €/month is accepted; the high bound
///    is not range-checked but is raised to at least the low bound.
///
/// Rounding is half-to-even, like Python's `round`.
pub fn to_monthly_gross(raw: &RawSalary, cfg: &Config) -> Option<MonthlyGross> {
    let currency = raw.currency.as_deref().unwrap_or("EUR").to_uppercase();
    let fx = *cfg.fx_to_eur.get(&currency)?;
    let (lo, hi) = (f64::from(raw.lo) * fx, f64::from(raw.hi) * fx);

    let period_factor = match raw.period {
        SalaryPeriod::Year => 1.0 / 12.0,
        SalaryPeriod::Hour => HOURS_PER_MONTH,
        SalaryPeriod::Month if lo > YEARLY_GUESS_ABOVE => 1.0 / 12.0,
        SalaryPeriod::Month => 1.0,
    };
    let net_factor = if raw.net { cfg.salary.net_to_gross } else { 1.0 };
    let (lo, hi) = (lo * period_factor * net_factor, hi * period_factor * net_factor);

    if !(MIN_MONTHLY_EUR..=MAX_MONTHLY_EUR).contains(&lo) {
        return None;
    }
    Some(MonthlyGross {
        lo: round_eur(lo),
        hi: round_eur(hi.max(lo)),
        net: raw.net,
    })
}

/// Round to whole EUR, half to even (Python's `round`), saturating at
/// `u32::MAX` (the high bound is not range-checked).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn round_eur(x: f64) -> u32 {
    x.round_ties_even() as u32
}

// ---- filter and score -------------------------------------------------------

/// Why the salary rule hides a job (spec §6.3). Stored as the English
/// [`key`](SalaryDrop::key) and translated at display time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SalaryDrop {
    /// The range is entirely below `salary.min` or above `salary.max`.
    OutOfRange,
    /// No usable salary and `salary.include_unknown` is off.
    NotStated,
}

impl SalaryDrop {
    /// The stored drop reason (the old app's `j["drop"]` text).
    pub fn key(self) -> &'static str {
        match self {
            Self::OutOfRange => "salary out of range",
            Self::NotStated => "salary not stated",
        }
    }
}

/// The salary filter (spec §6.3, task 1.4.4): hide a job if `hi < min` or
/// `lo > max` (a limit of 0 means none), or, with no salary, if
/// `include_unknown` is off.
///
/// `sal` is the [`to_monthly_gross`] result; `None` means not stated (or not
/// convertible, e.g. an unknown currency).
pub fn salary_filter(sal: Option<&MonthlyGross>, cfg: &SalaryConfig) -> Result<(), SalaryDrop> {
    match sal {
        Some(s) => {
            let below = cfg.min > 0.0 && f64::from(s.hi) < cfg.min;
            let above = cfg.max > 0.0 && f64::from(s.lo) > cfg.max;
            if below || above {
                Err(SalaryDrop::OutOfRange)
            } else {
                Ok(())
            }
        }
        None if cfg.include_unknown => Ok(()),
        None => Err(SalaryDrop::NotStated),
    }
}

/// The salary criterion score in 0–1 (spec §6.3, task 1.4.4):
/// `(mid − min) / (target − min)` clamped, with the old app's divisor floor of
/// 1; 1.0 whenever `target ≤ min`; `unknown_score` with no salary.
///
/// Call it only for jobs that passed [`salary_filter`].
pub fn salary_score(sal: Option<&MonthlyGross>, cfg: &SalaryConfig) -> f64 {
    let Some(s) = sal else {
        return cfg.unknown_score;
    };
    if cfg.target <= cfg.min {
        return 1.0;
    }
    let mid = (f64::from(s.lo) + f64::from(s.hi)) / 2.0;
    let span = (cfg.target - cfg.min).max(1.0);
    ((mid - cfg.min) / span).clamp(0.0, 1.0)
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

    /// A `RawSalary` literal for the conversion tests.
    fn raw(lo: u32, hi: u32, net: bool, period: SalaryPeriod, cur: Option<&str>) -> RawSalary {
        RawSalary {
            lo,
            hi,
            net,
            period,
            currency: cur.map(str::to_string),
        }
    }

    /// The spec §15 / old-suite cases: net "į rankas" × 1.65, and a yearly
    /// EUR range ÷ 12.
    #[test]
    fn to_monthly_gross_spec_cases() {
        let cfg = Config::default();

        let sal = parse_salary("2000 - 2600 € į rankas").expect("salary");
        let m = to_monthly_gross(&sal, &cfg).expect("in range");
        assert_eq!(
            m,
            MonthlyGross {
                lo: 3300,
                hi: 4290,
                net: true
            }
        );

        let m = to_monthly_gross(&raw(60_000, 72_000, false, SalaryPeriod::Year, Some("EUR")), &cfg).expect("in range");
        assert_eq!(
            m,
            MonthlyGross {
                lo: 5000,
                hi: 6000,
                net: false
            }
        );
    }

    /// Currency: absent → EUR, case-insensitive lookup, FX applied, unknown → None.
    #[test]
    fn to_monthly_gross_currency() {
        let cfg = Config::default();
        let month = SalaryPeriod::Month;

        let m = to_monthly_gross(&raw(3000, 4000, false, month, None), &cfg).expect("eur");
        assert_eq!((m.lo, m.hi), (3000, 4000));

        // USD 0.86: 5000 → 4300, 6000 → 5160; lowercase code still matches.
        let m = to_monthly_gross(&raw(5000, 6000, false, month, Some("usd")), &cfg).expect("usd");
        assert_eq!((m.lo, m.hi), (4300, 5160));

        // PLN 0.235: 10 000 → 2350.
        let m = to_monthly_gross(&raw(10_000, 10_000, false, month, Some("PLN")), &cfg).expect("pln");
        assert_eq!((m.lo, m.hi), (2350, 2350));

        assert!(to_monthly_gross(&raw(3000, 4000, false, month, Some("JPY")), &cfg).is_none());
        assert!(to_monthly_gross(&raw(3000, 4000, false, month, Some("")), &cfg).is_none());
    }

    /// Periods: hour × 168, year ÷ 12, and a "monthly" amount above 15 000
    /// after FX treated as yearly.
    #[test]
    fn to_monthly_gross_periods() {
        let cfg = Config::default();

        let m = to_monthly_gross(&raw(25, 30, false, SalaryPeriod::Hour, None), &cfg).expect("hour");
        assert_eq!((m.lo, m.hi), (4200, 5040));

        let m =
            to_monthly_gross(&raw(48_000, 48_000, false, SalaryPeriod::Month, None), &cfg).expect("monthly-as-yearly");
        assert_eq!((m.lo, m.hi), (4000, 4000));

        // Exactly 15 000 stays monthly.
        let m = to_monthly_gross(&raw(15_000, 15_000, false, SalaryPeriod::Month, None), &cfg).expect("monthly");
        assert_eq!(m.lo, 15_000);

        // The 15 000 test runs after FX: USD 17 000 → 14 620 EUR stays monthly.
        let m = to_monthly_gross(&raw(17_000, 17_000, false, SalaryPeriod::Month, Some("USD")), &cfg)
            .expect("monthly after fx");
        assert_eq!(m.lo, 14_620);
    }

    /// Range check on the low bound only (300–60 000 inclusive); the high
    /// bound is raised to the low bound but never range-checked.
    #[test]
    fn to_monthly_gross_range() {
        let cfg = Config::default();
        let month = SalaryPeriod::Month;
        let conv = |lo, hi| to_monthly_gross(&raw(lo, hi, false, month, None), &cfg);

        assert!(conv(299, 1000).is_none());
        assert_eq!(conv(300, 300).map(|m| m.lo), Some(300));
        // Hourly 12 € × 168 = 2016: fine; 1 € × 168 = 168: too low.
        let hour = |lo| to_monthly_gross(&raw(lo, lo, false, SalaryPeriod::Hour, None), &cfg);
        assert_eq!(hour(12).map(|m| m.lo), Some(2016));
        assert!(hour(1).is_none());
        // Yearly 800 000 → 66 667 / month: too high.
        assert!(to_monthly_gross(&raw(800_000, 800_000, false, SalaryPeriod::Year, None), &cfg).is_none());
        // Hourly 300 € × 168 = 50 400 accepted; hi 500 × 168 = 84 000 is not checked.
        let m = to_monthly_gross(&raw(300, 500, false, SalaryPeriod::Hour, None), &cfg).expect("hi unchecked");
        assert_eq!((m.lo, m.hi), (50_400, 84_000));
        // A reversed range: hi is raised to lo.
        assert_eq!(conv(5000, 4000).map(|m| (m.lo, m.hi)), Some((5000, 5000)));
    }

    /// Half-to-even rounding, like Python's `round`.
    #[test]
    fn to_monthly_gross_rounds_half_to_even() {
        let cfg = Config {
            fx_to_eur: std::collections::BTreeMap::from([("XXX".to_string(), 0.5)]),
            ..Default::default()
        };
        // 1001 × 0.5 = 500.5 → 500; 1003 × 0.5 = 501.5 → 502.
        let m = to_monthly_gross(&raw(1001, 1003, false, SalaryPeriod::Month, Some("XXX")), &cfg).expect("in range");
        assert_eq!((m.lo, m.hi), (500, 502));
    }

    /// A monthly gross range for the filter/score tests.
    fn gross(lo: u32, hi: u32) -> MonthlyGross {
        MonthlyGross { lo, hi, net: false }
    }

    /// A salary config with the given limits (other fields default).
    fn limits(min: f64, target: f64, max: f64) -> SalaryConfig {
        SalaryConfig {
            min,
            target,
            max,
            ..Default::default()
        }
    }

    /// Filter: `hi < min` / `lo > max` hide; overlapping ranges and the
    /// exact limits pass; 0 means no limit.
    #[test]
    fn salary_filter_range() {
        let cfg = limits(2500.0, 3000.0, 6000.0);
        let f = |lo, hi| salary_filter(Some(&gross(lo, hi)), &cfg);
        assert_eq!(f(1500, 2400), Err(SalaryDrop::OutOfRange));
        assert_eq!(f(6100, 7000), Err(SalaryDrop::OutOfRange));
        assert_eq!(f(2000, 2500), Ok(()), "hi == min passes");
        assert_eq!(f(6000, 8000), Ok(()), "lo == max passes");
        assert_eq!(f(2000, 9000), Ok(()), "range spanning both limits passes");

        let open = limits(0.0, 3000.0, 0.0);
        assert_eq!(salary_filter(Some(&gross(300, 300)), &open), Ok(()));
        assert_eq!(salary_filter(Some(&gross(60_000, 60_000)), &open), Ok(()));
        assert_eq!(SalaryDrop::OutOfRange.key(), "salary out of range");
    }

    /// Unknown salary: shown by default, hidden when `include_unknown` is off.
    #[test]
    fn salary_filter_unknown() {
        assert_eq!(salary_filter(None, &SalaryConfig::default()), Ok(()));
        let hide = SalaryConfig {
            include_unknown: false,
            ..Default::default()
        };
        assert_eq!(salary_filter(None, &hide), Err(SalaryDrop::NotStated));
        assert_eq!(SalaryDrop::NotStated.key(), "salary not stated");
    }

    /// Score: linear from min to target on the midpoint, clamped; 1.0 when
    /// target ≤ min; `unknown_score` with no salary.
    #[test]
    fn salary_score_cases() {
        let cfg = limits(2000.0, 3000.0, 0.0);
        let sc = |lo, hi| salary_score(Some(&gross(lo, hi)), &cfg);
        assert_eq!(sc(2400, 2600), 0.5);
        assert_eq!(sc(2000, 2000), 0.0);
        assert_eq!(sc(1000, 1500), 0.0, "clamped below");
        assert_eq!(sc(4000, 5000), 1.0, "clamped above");

        // Default config: min 0, target 3000 → 1500 scores 0.5.
        let d = SalaryConfig::default();
        assert_eq!(salary_score(Some(&gross(1000, 2000)), &d), 0.5);
        assert_eq!(salary_score(None, &d), 0.5);
        let custom = SalaryConfig {
            unknown_score: 0.3,
            ..Default::default()
        };
        assert_eq!(salary_score(None, &custom), 0.3);

        // target ≤ min → 1.0 for any salary.
        assert_eq!(salary_score(Some(&gross(500, 500)), &limits(3000.0, 3000.0, 0.0)), 1.0);
        assert_eq!(salary_score(Some(&gross(500, 500)), &limits(3000.0, 2000.0, 0.0)), 1.0);

        // Divisor floor of 1 when target − min < 1.
        assert_eq!(salary_score(Some(&gross(1000, 1000)), &limits(999.5, 1000.0, 0.0)), 0.5);
    }

    /// End to end, mirroring the old scan loop and the spec §15 kinds of
    /// salary: hourly, yearly, net, unknown currency, out of range.
    #[test]
    fn salary_pipeline_cases() {
        let cfg = Config {
            salary: limits(2500.0, 4000.0, 0.0),
            ..Default::default()
        };
        let run = |raw: RawSalary| {
            let m = to_monthly_gross(&raw, &cfg);
            salary_filter(m.as_ref(), &cfg.salary).map(|()| salary_score(m.as_ref(), &cfg.salary))
        };

        // Hourly 20 € × 168 = 3360 → (3360 − 2500) / 1500.
        let s = run(raw(20, 20, false, SalaryPeriod::Hour, None)).expect("hourly kept");
        assert!((s - 860.0 / 1500.0).abs() < 1e-9);
        // Yearly 60–72k → 5000–6000 → 1.0.
        assert_eq!(run(raw(60_000, 72_000, false, SalaryPeriod::Year, None)), Ok(1.0));
        // Net 2000–2600 → 3300–4290 gross; mid 3795 → 0.86.
        let s = run(parse_salary("2000 - 2600 € į rankas").expect("salary")).expect("net kept");
        assert!((s - 1295.0 / 1500.0).abs() < 1e-9);
        // Unknown currency → no salary → unknown_score (shown by default).
        assert_eq!(run(raw(3000, 4000, false, SalaryPeriod::Month, Some("JPY"))), Ok(0.5));
        // Below the minimum → hidden.
        assert_eq!(
            run(raw(1500, 2000, false, SalaryPeriod::Month, None)),
            Err(SalaryDrop::OutOfRange)
        );
    }
}
