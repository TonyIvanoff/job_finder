//! Reports after each scan (spec §10): a CSV of all collected jobs (UTF-8
//! with BOM, for Excel) and a standalone HTML report (askama, auto-escaped),
//! written to `reports/jobs_<date>.{csv,html}` + `reports/latest.html`;
//! and the notification text (spec §9).

use crate::i18n::t;
use crate::scan::RunStats;
use askama::Template;
use jf_core::config::{Config, Criterion, Region};
use jf_core::rank::ahp_weights;
use jf_platform::constants::{LATEST_REPORT, REPORTS_DIR};
use jf_sources::source::{SourceState, SourceStatus};
use jf_store::queries::{ResultWithJob, RunInfo};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Most distinct errors listed in the report (spec §10).
pub const MAX_ERRORS: usize = 15;

/// CSV header (spec §10 column order).
pub const CSV_HEADER: [&str; 13] = [
    "shown",
    "score",
    "fit",
    "new",
    "site",
    "title",
    "company",
    "salary_gross_month",
    "matched",
    "missing",
    "flags",
    "hidden_reason",
    "url",
];

/// Notification text after a scan (spec §9), in `lang`.
pub fn notification_text(lang: &str, shown: usize, new: usize) -> String {
    t(
        lang,
        "notifications.scan_done",
        &[("shown", &shown.to_string()), ("new", &new.to_string())],
    )
}

/// Everything a report shows.
#[derive(Debug, Clone, Copy)]
pub struct ReportInput<'a> {
    /// The run.
    pub run: &'a RunInfo,
    /// Its stats.
    pub stats: &'a RunStats,
    /// Its per-source status.
    pub sources: &'a [SourceStatus],
    /// Its results with their jobs (any order).
    pub results: &'a [ResultWithJob],
    /// The settings the run used.
    pub cfg: &'a Config,
    /// Interface language (`en` / `lt` / `ru`).
    pub lang: &'a str,
}

/// Where the reports went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportPaths {
    /// `jobs_<date>.csv`.
    pub csv: PathBuf,
    /// `jobs_<date>.html`.
    pub html: PathBuf,
    /// `latest.html`.
    pub latest: PathBuf,
}

/// The analysis fields a report shows.
#[derive(Debug, Clone, Default, PartialEq)]
struct Tags {
    /// Matched terms, all groups, in order.
    matched: Vec<String>,
    /// Missing groups.
    missing: Vec<String>,
    /// Red-flag texts.
    flags: Vec<String>,
    /// Fit components: role, skills, language, seniority.
    parts: [f64; 4],
}

/// Read the stored analysis JSON (missing parts stay empty).
fn tags(analysis: &str) -> Tags {
    let v: Value = serde_json::from_str(analysis).unwrap_or(Value::Null);
    let strings = |x: Option<&Value>| -> Vec<String> {
        x.and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default()
    };
    let mut matched: Vec<String> = Vec::new();
    if let Some(groups) = v.get("matched").and_then(Value::as_object) {
        for terms in groups.values() {
            for term in strings(Some(terms)) {
                if !matched.contains(&term) {
                    matched.push(term);
                }
            }
        }
    }
    for term in strings(v.get("custom")) {
        if !matched.contains(&term) {
            matched.push(term);
        }
    }
    let num = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    Tags {
        matched,
        missing: strings(v.get("missing")),
        flags: strings(v.get("flags")),
        parts: [num("role"), num("skills"), num("lang"), num("sen")],
    }
}

/// 0–1 as a whole percentage (clamped).
fn pct(x: f64) -> u32 {
    if x.is_finite() {
        // Clamped to 0–100 first, so the cast cannot truncate.
        (x.clamp(0.0, 1.0) * 100.0).round() as u32
    } else {
        0
    }
}

/// Monthly gross salary as plain numbers ("2500" / "2500-4000"), empty if
/// unknown.
fn salary_plain(r: &ResultWithJob) -> String {
    match (r.result.sal_lo, r.result.sal_hi) {
        (Some(lo), Some(hi)) if lo != hi => format!("{lo}-{hi}"),
        (Some(x), _) | (None, Some(x)) => x.to_string(),
        (None, None) => String::new(),
    }
}

/// A CSV cell safe from spreadsheet formulas: text starting with `=`, `+`,
/// `-`, `@`, tab or CR gets a leading apostrophe (site data is untrusted).
fn cell(s: &str) -> String {
    if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s.to_string()
    }
}

/// All results, best score first (ties keep their order).
fn by_score(results: &[ResultWithJob]) -> Vec<&ResultWithJob> {
    let mut v: Vec<&ResultWithJob> = results.iter().collect();
    v.sort_by(|a, b| b.result.score.total_cmp(&a.result.score));
    v
}

/// The CSV report (spec §10), with a UTF-8 BOM.
pub fn csv_report(results: &[ResultWithJob]) -> String {
    let mut w = csv::Writer::from_writer(Vec::new());
    let _ = w.write_record(CSV_HEADER);
    for r in by_score(results) {
        let tg = tags(&r.result.analysis_json);
        let yes = |b: bool| if b { "1" } else { "0" };
        let row = [
            yes(r.result.shown).to_string(),
            pct(r.result.score).to_string(),
            pct(r.result.fit).to_string(),
            yes(r.result.is_new).to_string(),
            cell(&r.job.site),
            cell(&r.job.title),
            cell(&r.job.company),
            salary_plain(r),
            cell(&tg.matched.join("; ")),
            cell(&tg.missing.join("; ")),
            cell(&tg.flags.join("; ")),
            cell(r.result.drop_reason.as_deref().unwrap_or("")),
            cell(&r.job.url),
        ];
        let _ = w.write_record(&row);
    }
    let body = w
        .into_inner()
        .map(String::from_utf8)
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    format!("\u{feff}{body}")
}

/// One job row of the HTML report.
#[derive(Debug, Clone)]
struct JobRow {
    /// Score, 0–100 (also the bar width).
    score: u32,
    /// Fit, 0–100.
    fit: u32,
    /// Title.
    title: String,
    /// Company.
    company: String,
    /// Link: http(s) only, else empty.
    url: String,
    /// Source key.
    site: String,
    /// Salary text.
    salary: String,
    /// Fit components text.
    parts: String,
    /// Analysis tags.
    tags: Tags,
}

/// One source row of the HTML report.
#[derive(Debug, Clone)]
struct SourceRow {
    /// Source key.
    source: String,
    /// Found jobs.
    found: usize,
    /// Requests.
    requests: usize,
    /// Status text.
    status: String,
    /// Detail pages queued.
    queued: usize,
}

/// The HTML report (template `templates/report.html`, auto-escaped).
#[derive(Template)]
#[template(path = "report.html")]
struct ReportHtml {
    /// Interface language.
    lang: String,
    /// Report title.
    title: String,
    /// "Scan N · date" (+ re-score note).
    subtitle: String,
    /// Funnel: label, count.
    funnel: Vec<(String, usize)>,
    /// "Shown: x new, y history".
    shown: String,
    /// Filter summary: label, value.
    filters: Vec<(String, String)>,
    /// AHP: criterion, weight %.
    ahp: Vec<(String, String)>,
    /// The CR line.
    cr: String,
    /// The fit formula.
    fit_formula: String,
    /// New jobs.
    new_rows: Vec<JobRow>,
    /// Shown jobs seen before.
    history_rows: Vec<JobRow>,
    /// Sources.
    sources: Vec<SourceRow>,
    /// Distinct errors (≤ 15).
    errors: Vec<String>,
    /// Labels by key (`report.<key>`).
    labels: std::collections::HashMap<&'static str, String>,
}

impl ReportHtml {
    /// A label (`report.<key>`), already translated.
    fn l(&self, key: &str) -> &str {
        self.labels.get(key).map_or("", String::as_str)
    }
}

/// Labels the template uses directly.
const LABELS: &[&str] = &[
    "funnel",
    "filters",
    "ahp",
    "criterion",
    "weight",
    "new_jobs",
    "no_new",
    "col_score",
    "col_job",
    "col_salary",
    "col_fit",
    "col_tags",
    "sources",
    "col_source",
    "col_found",
    "col_requests",
    "col_status",
    "col_queued",
    "errors",
];

/// Two decimals in the language's style (comma for lt/ru).
fn dec(lang: &str, x: f64) -> String {
    let s = format!("{x:.2}");
    if lang == "en" { s } else { s.replace('.', ",") }
}

/// Build the HTML report.
pub fn html_report(input: &ReportInput<'_>) -> String {
    let (lang, cfg, st) = (input.lang, input.cfg, input.stats);
    let r = |key: &str, params: &[(&str, &str)]| t(lang, &format!("report.{key}"), params);
    let date = input.run.started.get(..10).unwrap_or(&input.run.started);
    let mut subtitle = r("run", &[("id", &input.run.id.to_string()), ("date", date)]);
    if let Some(of) = st.rescore_of {
        subtitle = format!("{subtitle} · {}", r("rescore_of", &[("id", &of.to_string())]));
    }
    let funnel = vec![
        (r("collected", &[]), st.raw),
        (r("after_exclude", &[]), st.after_exclude),
        (r("analyzed_full", &[]), st.analyzed_full),
        (r("cut_geo", &[]), st.cut_geo),
        (r("cut_salary", &[]), st.cut_salary),
        (r("cut_score", &[]), st.cut_score),
    ];
    let shown = r(
        "shown",
        &[
            ("new", &st.new.to_string()),
            ("history", &st.shown.saturating_sub(st.new).to_string()),
        ],
    );
    let regions: Vec<String> = cfg
        .regions
        .iter()
        .map(|g| match g {
            Region::Lt => r("region_lt", &[]),
            Region::Eu => r("region_eu", &[]),
        })
        .collect();
    let unknown = if cfg.salary.include_unknown {
        "included"
    } else {
        "hidden"
    };
    let filters = vec![
        (r("min_score", &[]), format!("{}", pct(cfg.min_score))),
        (r("min_fit", &[]), format!("{}", pct(cfg.min_fit))),
        (r("salary_min", &[]), format!("{:.0} €", cfg.salary.min)),
        (r("salary_unknown", &[]), r(unknown, &[])),
        (r("stop_words", &[]), cfg.exclude.join(", ")),
        (r("regions", &[]), regions.join(", ")),
    ];
    let ahp_res = ahp_weights(&cfg.ahp_matrix);
    let ahp = cfg
        .criteria
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let name = match c {
                Criterion::Fit => r("crit_fit", &[]),
                Criterion::Salary => r("crit_salary", &[]),
                Criterion::Location => r("crit_location", &[]),
            };
            let w = ahp_res.as_ref().and_then(|a| a.weights.get(i)).copied().unwrap_or(0.0);
            (name, format!("{:.0} %", w * 100.0))
        })
        .collect();
    let cr = ahp_res.as_ref().map_or_else(String::new, |a| {
        let verdict = r(
            if a.is_consistent() {
                "consistent"
            } else {
                "inconsistent"
            },
            &[],
        );
        r("cr", &[("cr", &dec(lang, a.cr)), ("verdict", &verdict)])
    });
    let fw = &cfg.profile.fit_weights;
    let fit_formula = r(
        "fit_formula",
        &[
            ("role", &dec(lang, fw.role)),
            ("skills", &dec(lang, fw.skills)),
            ("lang", &dec(lang, fw.language)),
            ("sen", &dec(lang, fw.seniority)),
        ],
    );
    let salary_none = r("salary_none", &[]);
    let row = |x: &ResultWithJob| {
        let tg = tags(&x.result.analysis_json);
        let s = salary_plain(x);
        let parts = r(
            "fit_parts",
            &[
                ("role", &pct(tg.parts[0]).to_string()),
                ("skills", &pct(tg.parts[1]).to_string()),
                ("lang", &pct(tg.parts[2]).to_string()),
                ("sen", &pct(tg.parts[3]).to_string()),
            ],
        );
        let url = &x.job.url;
        JobRow {
            score: pct(x.result.score),
            fit: pct(x.result.fit),
            title: x.job.title.clone(),
            company: x.job.company.clone(),
            url: if url.starts_with("https://") || url.starts_with("http://") {
                url.clone()
            } else {
                String::new()
            },
            site: x.job.site.clone(),
            salary: if s.is_empty() {
                salary_none.clone()
            } else {
                format!(
                    "{}{} €",
                    if x.result.sal_net == Some(true) { "≈ " } else { "" },
                    s.replace('-', "–")
                )
            },
            parts,
            tags: tg,
        }
    };
    let sorted = by_score(input.results);
    let new_rows = sorted
        .iter()
        .filter(|x| x.result.shown && x.result.is_new)
        .map(|x| row(x))
        .collect();
    let history_rows: Vec<JobRow> = sorted
        .iter()
        .filter(|x| x.result.shown && !x.result.is_new)
        .map(|x| row(x))
        .collect();
    let sources = input
        .sources
        .iter()
        .map(|s| SourceRow {
            source: s.source.clone(),
            found: s.found,
            requests: s.requests,
            status: match &s.state {
                SourceState::Ok => r("status_ok", &[]),
                SourceState::PausedUntil { until } => r(
                    "status_paused",
                    &[(
                        "until",
                        &until.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string(),
                    )],
                ),
                SourceState::Robots => r("status_robots", &[]),
                SourceState::Error => r("status_error", &[]),
            },
            queued: s.queued,
        })
        .collect();
    let mut seen = BTreeSet::new();
    let errors = input
        .sources
        .iter()
        .filter_map(|s| s.last_error.as_ref().map(|e| format!("{}: {e}", s.source)))
        .filter(|e| seen.insert(e.clone()))
        .take(MAX_ERRORS)
        .collect();
    let mut labels: std::collections::HashMap<&'static str, String> = LABELS.iter().map(|k| (*k, r(k, &[]))).collect();
    labels.insert(
        "history_jobs",
        r("history_jobs", &[("n", &history_rows.len().to_string())]),
    );
    let page = ReportHtml {
        lang: lang.to_string(),
        title: r("title", &[]),
        subtitle,
        funnel,
        shown,
        filters,
        ahp,
        cr,
        fit_formula,
        new_rows,
        history_rows,
        sources,
        errors,
        labels,
    };
    page.render().unwrap_or_default()
}

/// Write `jobs_<date>.csv`, `jobs_<date>.html` and `latest.html` under
/// `<data>/reports/` (date = the run's start date; a later scan the same day
/// replaces that day's files).
pub fn write_reports(data_dir: &Path, input: &ReportInput<'_>) -> std::io::Result<ReportPaths> {
    let dir = data_dir.join(REPORTS_DIR);
    std::fs::create_dir_all(&dir)?;
    let date: String = input
        .run
        .started
        .chars()
        .take(10)
        .filter(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    let paths = ReportPaths {
        csv: dir.join(format!("jobs_{date}.csv")),
        html: dir.join(format!("jobs_{date}.html")),
        latest: dir.join(LATEST_REPORT),
    };
    let html = html_report(input);
    write_atomic(&paths.csv, &csv_report(input.results))?;
    write_atomic(&paths.html, &html)?;
    write_atomic(&paths.latest, &html)?;
    Ok(paths)
}

/// The language code of a config's interface language.
pub fn lang_code(cfg: &Config) -> &'static str {
    match cfg.ui_lang {
        jf_core::config::UiLang::En => "en",
        jf_core::config::UiLang::Lt => "lt",
        jf_core::config::UiLang::Ru => "ru",
    }
}

/// Why the reports of a run could not be written.
#[derive(Debug, thiserror::Error)]
pub enum ReportError {
    /// The run does not exist.
    #[error("no such run: {0}")]
    NoSuchRun(i64),
    /// The database failed.
    #[error(transparent)]
    Store(#[from] jf_store::StoreError),
    /// Writing a file failed.
    #[error("could not write the report: {0}")]
    Io(#[from] std::io::Error),
}

impl ReportError {
    /// Stable error code for the UI.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoSuchRun(_) => "NO_SUCH_RUN",
            Self::Store(e) => e.code(),
            Self::Io(_) => "REPORT_ERROR",
        }
    }
}

/// Load run `run_id` from the store and write its reports.
pub fn write_run_reports(
    data_dir: &Path,
    store: &std::sync::Mutex<jf_store::Store>,
    run_id: i64,
    cfg: &Config,
) -> Result<ReportPaths, ReportError> {
    let (run, results) = crate::scan::db(store, |s| Ok((s.get_run(run_id)?, s.run_all_results(run_id)?)))?;
    let run = run.ok_or(ReportError::NoSuchRun(run_id))?;
    let stats: RunStats = run
        .stats_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default();
    let sources: Vec<SourceStatus> = run
        .sources_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default();
    let input = ReportInput {
        run: &run,
        stats: &stats,
        sources: &sources,
        results: &results,
        cfg,
        lang: lang_code(cfg),
    };
    Ok(write_reports(data_dir, &input)?)
}

/// Write via a temporary file and a rename.
fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use chrono::{TimeZone, Utc};
    use jf_store::queries::{JobListing, StoredResult};

    /// A result row.
    fn res(id: &str, score: f64, shown: bool, new: bool, title: &str, url: &str) -> ResultWithJob {
        ResultWithJob {
            result: StoredResult {
                run_id: 1,
                job_id: id.into(),
                score,
                fit: 0.5,
                sal_lo: Some(2500),
                sal_hi: if shown { Some(4000) } else { None },
                sal_net: Some(!new),
                shown,
                is_new: new,
                drop_reason: (!shown).then(|| "below threshold".to_string()),
                region: "lt".into(),
                geo: String::new(),
                analysis_json: r#"{"matched":{"PM":["jira","scrum"]},"missing":["ITSM/Support"],"flags":["sales"],"custom":["scrum","itil"],"role":1.0,"skills":0.5,"lang":0.5,"sen":1.0}"#.into(),
            },
            job: JobListing {
                title: title.into(),
                company: "Acme".into(),
                url: url.into(),
                site: "cvbankas".into(),
                ..JobListing::default()
            },
        }
    }

    /// Three results: new shown, history shown, hidden.
    fn results() -> Vec<ResultWithJob> {
        vec![
            res("a", 0.40, false, false, "=HYPERLINK(\"x\")", "https://x.lt/1"),
            res("b", 0.90, true, true, "Project <b>manager</b>", "https://x.lt/2"),
            res("c", 0.70, true, false, "Old job", "javascript:alert(1)"),
        ]
    }

    /// A run row.
    fn run(stats: &RunStats) -> RunInfo {
        RunInfo {
            id: 3,
            started: "2026-12-08T09:00:00".into(),
            finished: Some("2026-12-08T09:10:00".into()),
            regions: "lt,eu".into(),
            status: "done".into(),
            stats_json: serde_json::to_string(stats).ok(),
            sources_json: None,
        }
    }

    /// Sources with duplicate and many errors.
    fn sources() -> Vec<SourceStatus> {
        let mut out = Vec::new();
        for i in 0..20 {
            let mut s = SourceStatus::new(&format!("s{i}"));
            s.error(&format!("HTTP 500 <x> {i}"));
            out.push(s);
        }
        let mut dup = SourceStatus::new("s0");
        dup.error("HTTP 500 <x> 0");
        out.insert(1, dup);
        out[2].state = SourceState::PausedUntil {
            until: Utc.with_ymd_and_hms(2026, 12, 8, 12, 0, 0).unwrap(),
        };
        out[3].state = SourceState::Robots;
        out
    }

    #[test]
    fn csv_has_bom_header_order_and_no_formulas() {
        let csv = csv_report(&results());
        assert!(csv.starts_with('\u{feff}'));
        let mut lines = csv.trim_start_matches('\u{feff}').lines();
        assert_eq!(lines.next().unwrap(), CSV_HEADER.join(","));
        let first = lines.next().unwrap();
        assert!(first.starts_with("1,90,50,1,cvbankas,Project <b>manager</b>,Acme,2500-4000,jira; scrum; itil,ITSM/Support,sales,,https://x.lt/2"), "{first}");
        assert!(lines.next().unwrap().starts_with("1,70,"));
        let last = lines.next().unwrap();
        assert!(
            last.contains(",\"'=HYPERLINK(\"\"x\"\")\","),
            "formula neutralised: {last}"
        );
        assert!(last.contains(",2500,") && last.contains("below threshold"));
        assert_eq!(cell("-5"), "'-5");
        assert_eq!(cell("ok"), "ok");
    }

    #[test]
    fn html_escapes_and_splits() {
        let stats = RunStats {
            raw: 10,
            after_exclude: 8,
            analyzed_full: 5,
            cut_score: 6,
            shown: 2,
            new: 1,
            rescore_of: Some(2),
            ..RunStats::default()
        };
        let (rs, srcs, cfg) = (results(), sources(), Config::default());
        let r = run(&stats);
        let input = ReportInput {
            run: &r,
            stats: &stats,
            sources: &srcs,
            results: &rs,
            cfg: &cfg,
            lang: "en",
        };
        let html = html_report(&input);
        assert!(
            html.contains("Project &#60;b&#62;manager&#60;/b&#62;")
                || html.contains("Project &lt;b&gt;manager&lt;/b&gt;")
        );
        assert!(!html.contains("<b>manager"));
        assert!(!html.contains("javascript:"), "non-http links dropped");
        assert!(html.contains("Scan 3 · 2026-12-08 · Re-score of scan 2"));
        assert!(html.contains("Shown: 1 new, 1 history"));
        assert!(html.contains("History (1)"));
        assert!(html.contains("≈ 2500–4000 €"), "net-converted salary marked");
        assert!(html.contains("role 100 · skills 50 · language 50 · seniority 100"));
        assert!(html.contains("blocked by robots.txt") && html.contains("paused until"));
        assert_eq!(html.matches("<li>").count(), MAX_ERRORS, "≤ 15 distinct errors");
        assert!(html.contains("CR = 0.00: consistent"));
        assert!(html.contains("Fit = 0.40·role"));
        let lt = html_report(&ReportInput { lang: "lt", ..input });
        assert!(lt.contains("<html lang=\"lt\">") && lt.contains("Nauji skelbimai") && lt.contains("0,40·pareigos"));
    }

    #[test]
    fn writes_files() {
        let dir = tempfile::tempdir().unwrap();
        let stats = RunStats::default();
        let (rs, cfg) = (results(), Config::default());
        let r = run(&stats);
        let input = ReportInput {
            run: &r,
            stats: &stats,
            sources: &[],
            results: &rs,
            cfg: &cfg,
            lang: "ru",
        };
        let p = write_reports(dir.path(), &input).unwrap();
        assert!(p.csv.ends_with("reports/jobs_2026-12-08.csv"));
        assert!(p.html.ends_with("reports/jobs_2026-12-08.html"));
        assert_eq!(
            std::fs::read_to_string(&p.latest).unwrap(),
            std::fs::read_to_string(&p.html).unwrap()
        );
        assert!(std::fs::read_to_string(&p.latest).unwrap().contains("Новые вакансии"));
        assert_eq!(
            std::fs::read_dir(dir.path().join("reports")).unwrap().count(),
            3,
            "no temp files left"
        );
    }

    #[test]
    fn notification_per_language() {
        assert_eq!(notification_text("en", 12, 3), "12 matching jobs, 3 new");
        assert_eq!(notification_text("lt", 12, 3), "Tinkamų skelbimų: 12, naujų: 3");
        assert_eq!(notification_text("ru", 12, 3), "12 подходящих вакансий, новых: 3");
        assert_eq!(notification_text("de", 1, 0), "1 matching jobs, 0 new");
    }
}
