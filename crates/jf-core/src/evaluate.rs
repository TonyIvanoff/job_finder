//! Evaluation of a collected job pool (spec §5 step 7, §6, §6.6; plan task
//! 1.7.3; the old app's `evaluate`): fit, salary, location, TOPSIS score,
//! filters, new/recent marks and the shown list. No network, no clock.

use crate::config::{Config, Criterion, Region};
use crate::fit::{Analysis, FitAnalyzer};
use crate::job::JobText;
use crate::location::{eu_eligibility, lt_location_score};
use crate::rank::{Ahp, ahp_weights, topsis_abs};
use crate::salary::{MonthlyGross, RawSalary, SalaryDrop, parse_salary, salary_filter, salary_score, to_monthly_gross};
use std::collections::HashMap;

/// Location score of a remote-EU job whose location is not eligible, when
/// `strict_eu_eligibility` is off (spec §6.4).
const INELIGIBLE_EU_SCORE: f64 = 0.2;

/// How much of the location text the "remote only for: …" reason keeps.
const DROP_GEO_CHARS: usize = 60;

/// One collected job, as `evaluate` reads it.
#[derive(Debug, Clone, Copy)]
pub struct PoolJob<'a> {
    /// Stable job id (`<site>:<num>`).
    pub id: &'a str,
    /// The region of the source that found it.
    pub region: Region,
    /// Location / eligibility text from the source (remote-EU jobs).
    pub geo: &'a str,
    /// Title, company, details, description and URL.
    pub text: JobText<'a>,
    /// Salary from an API or JSON-LD, if any; otherwise it is parsed from the
    /// details and title.
    pub salary: Option<&'a RawSalary>,
}

/// Why a job is not shown (stored as its English [`text`](DropReason::text)).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropReason {
    /// A remote-EU job not open to Lithuania under `strict_eu_eligibility`;
    /// carries the first 60 characters of its location text.
    RemoteOnlyFor(String),
    /// The salary filter hid it.
    Salary(SalaryDrop),
    /// Score below `min_score` or fit below `min_fit`.
    BelowThreshold,
}

impl DropReason {
    /// The stored drop reason (the old app's `j["drop"]`).
    pub fn text(&self) -> String {
        match self {
            Self::RemoteOnlyFor(geo) => format!("remote only for: {geo}"),
            Self::Salary(d) => d.key().to_string(),
            Self::BelowThreshold => "below threshold".to_string(),
        }
    }
}

/// The evaluation of one pool job. Scores a filter stopped short of are
/// `None` (the old app left them unset).
#[derive(Debug, Clone, PartialEq)]
pub struct EvaluatedJob<T> {
    /// Fit analysis (done for every job, even dropped ones).
    pub analysis: Analysis,
    /// Salary as monthly gross EUR, if one was found and converted.
    pub salary: Option<MonthlyGross>,
    /// Salary criterion, once past the salary filter.
    pub salary_score: Option<f64>,
    /// Location criterion, once past the eligibility filter.
    pub location_score: Option<f64>,
    /// TOPSIS score, once every criterion is known.
    pub score: Option<f64>,
    /// First time this job was ever seen (`now` for a new job).
    pub first_seen: T,
    /// Never seen before this run.
    pub is_new: bool,
    /// First seen within the "New" window (spec §6.6).
    pub recent: bool,
    /// Why it is hidden; `None` = shown.
    pub drop: Option<DropReason>,
}

/// Funnel counts produced by `evaluate` (the rest of a run's stats come from
/// the pipeline).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EvalStats {
    /// Hidden as not eligible from Lithuania.
    pub cut_geo: usize,
    /// Hidden by the salary filter.
    pub cut_salary: usize,
    /// Hidden as below the score/fit thresholds.
    pub cut_score: usize,
    /// Shown jobs.
    pub shown: usize,
    /// Shown jobs never seen before this run.
    pub new: usize,
    /// Shown jobs first seen within the "New" window.
    pub recent: usize,
}

/// The evaluation of a whole pool.
#[derive(Debug, Clone, PartialEq)]
pub struct Evaluation<T> {
    /// One entry per pool job, in pool order.
    pub jobs: Vec<EvaluatedJob<T>>,
    /// Indices into `jobs` of the shown jobs, best score first (ties keep pool
    /// order).
    pub shown: Vec<usize>,
    /// Funnel counts.
    pub stats: EvalStats,
    /// The AHP weights and consistency figures used.
    pub ahp: Ahp,
}

/// The default matrix's AHP result (weights 4/7, 2/7, 1/7; perfectly
/// consistent), used when `cfg.ahp_matrix` is not a valid matrix.
fn default_ahp() -> Ahp {
    Ahp {
        weights: vec![4.0 / 7.0, 2.0 / 7.0, 1.0 / 7.0],
        lambda_max: 3.0,
        ci: 0.0,
        cr: 0.0,
    }
}

/// Evaluate a collected pool (spec §6, task 1.7.3; the old `evaluate`).
///
/// For every job, in the old order: fit analysis → salary (the source's own,
/// else parsed from details + title) converted to monthly gross → salary
/// filter (`salary out of range` / `salary not stated`) → location: remote-EU
/// eligibility (`remote only for: …` under `strict_eu_eligibility`, else
/// 0.2) or the LT location score → TOPSIS over `cfg.criteria` with the AHP
/// weights → shown iff `score ≥ min_score` and `fit ≥ min_fit`, else
/// `below threshold`.
///
/// `seen` maps the ids of jobs from earlier runs to their first-seen time;
/// `now` is this run's time and `window_start` the start of the "New" window
/// (`now − new_window_hours`, computed by the caller's clock). Any ordered
/// timestamp type works (e.g. ISO-8601 strings of one fixed format).
pub fn evaluate<T: Ord + Clone>(
    pool: &[PoolJob<'_>],
    cfg: &Config,
    seen: &HashMap<String, T>,
    now: &T,
    window_start: &T,
) -> Evaluation<T> {
    let ahp = ahp_weights(&cfg.ahp_matrix).unwrap_or_else(default_ahp);
    let analyzer = FitAnalyzer::new(&cfg.profile);
    let mut stats = EvalStats::default();

    let jobs: Vec<EvaluatedJob<T>> = pool
        .iter()
        .map(|job| {
            let first_seen = seen.get(job.id).cloned();
            let is_new = first_seen.is_none();
            let first_seen = first_seen.unwrap_or_else(|| now.clone());
            let recent = first_seen >= *window_start;
            let mut ev = EvaluatedJob {
                analysis: analyzer.analyze(&job.text),
                salary: None,
                salary_score: None,
                location_score: None,
                score: None,
                first_seen,
                is_new,
                recent,
                drop: None,
            };

            let raw = job
                .salary
                .cloned()
                .or_else(|| parse_salary(&format!("{} {}", job.text.details, job.text.title)));
            ev.salary = raw.as_ref().and_then(|r| to_monthly_gross(r, cfg));
            if let Err(d) = salary_filter(ev.salary.as_ref(), &cfg.salary) {
                ev.drop = Some(DropReason::Salary(d));
                stats.cut_salary += 1;
                return ev;
            }
            let sal = salary_score(ev.salary.as_ref(), &cfg.salary);
            ev.salary_score = Some(sal);

            let loc = match job.region {
                Region::Eu => match eu_eligibility(job.geo) {
                    Some(el) => el,
                    None if cfg.strict_eu_eligibility => {
                        let geo = job.geo.chars().take(DROP_GEO_CHARS).collect();
                        ev.drop = Some(DropReason::RemoteOnlyFor(geo));
                        stats.cut_geo += 1;
                        return ev;
                    }
                    None => INELIGIBLE_EU_SCORE,
                },
                Region::Lt => lt_location_score(&job.text, cfg),
            };
            ev.location_score = Some(loc);

            let fit = ev.analysis.fit;
            let values: Vec<f64> = cfg
                .criteria
                .iter()
                .map(|c| match c {
                    Criterion::Fit => fit,
                    Criterion::Salary => sal,
                    Criterion::Location => loc,
                })
                .collect();
            let score = topsis_abs(&values, &ahp.weights);
            ev.score = Some(score);
            if !(score >= cfg.min_score && fit >= cfg.min_fit) {
                ev.drop = Some(DropReason::BelowThreshold);
                stats.cut_score += 1;
            }
            ev
        })
        .collect();

    let mut shown: Vec<usize> = (0..jobs.len()).filter(|&i| jobs[i].drop.is_none()).collect();
    shown.sort_by(|&a, &b| {
        let score = |i: usize| jobs[i].score.unwrap_or(0.0);
        score(b).total_cmp(&score(a))
    });
    stats.shown = shown.len();
    stats.new = shown.iter().filter(|&&i| jobs[i].is_new).count();
    stats.recent = shown.iter().filter(|&&i| jobs[i].recent).count();

    Evaluation {
        jobs,
        shown,
        stats,
        ahp,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::fit::FitFlag;
    use crate::salary::SalaryPeriod;

    /// A profile that makes "IT Project Manager" postings fit well.
    fn cfg() -> Config {
        let mut cfg = Config::default();
        cfg.profile.target_roles = vec!["project manager".into()];
        cfg.profile.custom_skills = vec!["jira".into(), "scrum".into()];
        cfg
    }

    /// An LT job with the given id, title and details.
    fn lt<'a>(id: &'a str, title: &'a str, details: &'a str) -> PoolJob<'a> {
        PoolJob {
            id,
            region: Region::Lt,
            geo: "",
            text: JobText {
                title,
                details,
                description: "Jira, Scrum. Hybrid work in Vilnius.",
                url: "https://x.lt/j",
                ..Default::default()
            },
            salary: None,
        }
    }

    /// An EU remote job with the given location text.
    fn eu<'a>(id: &'a str, geo: &'a str) -> PoolJob<'a> {
        PoolJob {
            region: Region::Eu,
            geo,
            ..lt(id, "IT Project Manager", "")
        }
    }

    /// Run `evaluate` with string timestamps (now = "2026-12-07T12:00:00",
    /// window from "2026-12-06T12:00:00").
    fn run<'a>(pool: &[PoolJob<'a>], cfg: &Config, seen: &[(&str, &str)]) -> Evaluation<String> {
        let seen: HashMap<String, String> = seen.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        evaluate(
            pool,
            cfg,
            &seen,
            &"2026-12-07T12:00:00".to_string(),
            &"2026-12-06T12:00:00".to_string(),
        )
    }

    /// Every drop reason, the shown list sorted by score, and the stats.
    #[test]
    fn evaluate_drops_and_order() {
        let mut cfg = cfg();
        cfg.salary.min = 2500.0;
        cfg.salary.target = 6000.0; // mid 3500 → 0.29, 5000 → 0.71
        let mut accountant = lt("a:4", "Accountant", "");
        accountant.text.description = "Bookkeeping in the office.";
        let pool = [
            lt("a:1", "IT Project Manager", "3000 - 4000 €"), // shown
            lt("a:2", "IT Project Manager", "1000 - 1500 €"), // salary out of range
            eu("b:3", "United States"),                       // remote only for
            accountant,                                       // below threshold
            lt("a:5", "Senior IT Project Manager", "5000 €"), // shown, higher salary
        ];
        let ev = run(&pool, &cfg, &[]);
        let drops: Vec<Option<String>> = ev.jobs.iter().map(|j| j.drop.as_ref().map(DropReason::text)).collect();
        assert_eq!(
            drops,
            vec![
                None,
                Some("salary out of range".into()),
                Some("remote only for: United States".into()),
                Some("below threshold".into()),
                None,
            ]
        );
        assert_eq!(ev.shown, vec![4, 0]);
        assert_eq!(
            ev.stats,
            EvalStats {
                cut_geo: 1,
                cut_salary: 1,
                cut_score: 1,
                shown: 2,
                new: 2,
                recent: 2,
            }
        );
        // Scores stop where a filter stopped the job; analysis always runs.
        assert_eq!(ev.jobs[1].salary_score, None);
        assert!(ev.jobs[2].salary_score.is_some() && ev.jobs[2].location_score.is_none());
        assert!(ev.jobs[3].score.is_some());
        assert!(ev.jobs.iter().all(|j| j.analysis.role >= 0.0));
    }

    /// Unknown salary: shown with `unknown_score`, or hidden as not stated.
    #[test]
    fn evaluate_unknown_salary() {
        let mut cfg = cfg();
        let pool = [lt("a:1", "IT Project Manager", "")];
        let ev = run(&pool, &cfg, &[]);
        assert_eq!(ev.jobs[0].salary_score, Some(0.5));
        assert!(ev.jobs[0].drop.is_none());

        cfg.salary.include_unknown = false;
        let ev = run(&pool, &cfg, &[]);
        assert_eq!(ev.jobs[0].drop, Some(DropReason::Salary(SalaryDrop::NotStated)));
        assert_eq!(ev.stats.cut_salary, 1);
    }

    /// The source's own salary wins over the text; it is converted.
    #[test]
    fn evaluate_source_salary() {
        let api = RawSalary {
            lo: 60_000,
            hi: 72_000,
            net: false,
            period: SalaryPeriod::Year,
            currency: Some("EUR".into()),
        };
        let mut job = lt("a:1", "IT Project Manager", "1000 €");
        job.salary = Some(&api);
        let ev = run(&[job], &cfg(), &[]);
        assert_eq!(ev.jobs[0].salary.map(|s| (s.lo, s.hi)), Some((5000, 6000)));
    }

    /// EU eligibility: scores, the strict switch, and the 60-char cut.
    #[test]
    fn evaluate_eu_eligibility() {
        let mut cfg = cfg();
        let long = "United States, Canada, Mexico, Brazil, Argentina, Chile, Peru, Colombia";
        let pool = [eu("b:1", "Europe"), eu("b:2", "Worldwide"), eu("b:3", long)];
        let ev = run(&pool, &cfg, &[]);
        assert_eq!(ev.jobs[0].location_score, Some(1.0));
        assert_eq!(ev.jobs[1].location_score, Some(0.8));
        let want: String = long.chars().take(60).collect();
        assert_eq!(ev.jobs[2].drop, Some(DropReason::RemoteOnlyFor(want)));

        cfg.strict_eu_eligibility = false;
        let ev = run(&pool, &cfg, &[]);
        assert_eq!(ev.jobs[2].location_score, Some(0.2));
        assert!(!matches!(ev.jobs[2].drop, Some(DropReason::RemoteOnlyFor(_))));
        assert_eq!(ev.stats.cut_geo, 0);
    }

    /// New vs history: `is_new` = never seen; `recent` = first seen within
    /// the window; first_seen carried from `seen` or set to now.
    #[test]
    fn evaluate_new_and_recent() {
        let pool = [
            lt("a:1", "IT Project Manager", ""),
            lt("a:2", "IT Project Manager", ""),
            lt("a:3", "IT Project Manager", ""),
        ];
        let seen = [("a:2", "2026-12-06T18:00:00"), ("a:3", "2026-11-01T09:00:00")];
        let ev = run(&pool, &cfg(), &seen);
        let marks: Vec<(bool, bool, &str)> = ev
            .jobs
            .iter()
            .map(|j| (j.is_new, j.recent, j.first_seen.as_str()))
            .collect();
        assert_eq!(
            marks,
            vec![
                (true, true, "2026-12-07T12:00:00"),
                (false, true, "2026-12-06T18:00:00"),
                (false, false, "2026-11-01T09:00:00"),
            ]
        );
        assert_eq!((ev.stats.shown, ev.stats.new, ev.stats.recent), (3, 1, 2));
    }

    /// Thresholds: `min_fit` alone can hide a high-scoring job; ties keep
    /// pool order; flags from the analysis are kept.
    #[test]
    fn evaluate_thresholds_and_ties() {
        let mut cfg = cfg();
        let pool = [lt("a:1", "IT Project Manager", ""), lt("a:2", "IT Project Manager", "")];
        let ev = run(&pool, &cfg, &[]);
        assert_eq!(ev.shown, vec![0, 1]);

        cfg.min_fit = 0.99;
        cfg.min_score = 0.0;
        let ev = run(&pool, &cfg, &[]);
        assert!(ev.shown.is_empty());
        assert_eq!(ev.stats.cut_score, 2);

        let mut job = lt("a:3", "IT Project Manager", "");
        job.text.description = "";
        let ev = run(&[job], &Config::default(), &[]);
        assert!(ev.jobs[0].analysis.flags.contains(&FitFlag::TitleOnly));
    }

    /// The AHP fallback equals the default matrix's result; an invalid
    /// matrix falls back instead of failing.
    #[test]
    fn evaluate_ahp_fallback() {
        let def = ahp_weights(&Config::default().ahp_matrix).expect("valid");
        let fb = default_ahp();
        assert!(def.weights.iter().zip(&fb.weights).all(|(a, b)| (a - b).abs() < 1e-12));

        let mut cfg = cfg();
        cfg.ahp_matrix[0][1] = 0.0;
        let ev = run(&[lt("a:1", "IT Project Manager", "")], &cfg, &[]);
        assert_eq!(ev.ahp, fb);
        assert!(ev.jobs[0].score.is_some());
    }
}
