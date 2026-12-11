//! Performance check (plan 12.2): 50 000 jobs and 500 runs, every read query under 200 ms.
//! Slow to fill (about a minute), so opt-in: `cargo test -p jf-store --release --test perf -- --ignored --nocapture`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use jf_store::Store;
use jf_store::jobs::JobRow;
use jf_store::results::ResultRow;
use jf_store::runs::RunSave;
use std::time::{Duration, Instant};

/// Jobs ever stored.
const JOBS: usize = 50_000;
/// Completed scans.
const RUNS: usize = 500;
/// Jobs collected per scan (the first real scan collected about 1 500).
const PER_RUN: usize = 1_500;
/// Each scan's window of jobs moves on by this many, so jobs recur over ~15 scans.
const STEP: usize = 100;
/// The target per query.
const LIMIT: Duration = Duration::from_millis(200);

/// Time `f` (best of 3, so a cold cache does not decide) and print it.
fn timed<T>(name: &str, mut f: impl FnMut() -> T) -> (Duration, T) {
    let mut best = Duration::MAX;
    let mut out = None;
    for _ in 0..3 {
        let t = Instant::now();
        let v = f();
        best = best.min(t.elapsed());
        out = Some(v);
    }
    println!("{name:<18} {:>7.1} ms", best.as_secs_f64() * 1000.0);
    (best, out.expect("ran"))
}

#[test]
#[ignore = "slow: fills a 50k-job database; run in --release"]
fn queries_stay_under_200_ms_at_50k_jobs_and_500_runs() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("jobs.db")).unwrap();

    let ids: Vec<String> = (0..JOBS).map(|i| format!("site{}:{i}", i % 10)).collect();
    let urls: Vec<String> = (0..JOBS).map(|i| format!("https://example.com/job/{i}")).collect();
    let titles: Vec<String> = (0..JOBS).map(|i| format!("Operations manager {i}")).collect();
    let desc = "Lorem ipsum dolor sit amet, project delivery and team leadership. ".repeat(30);
    let analysis = r#"{"matched":{"Data/Analytics":["sql","power bi"],"People management":["team lead"]},"missing":["Cloud/Infrastructure"],"flags":[],"custom":["kpi","finance"],"role":1.0,"skills":0.75,"lang":0.5,"sen":1.0}"#;
    let sources = r#"[{"source":"cvbankas","found":300},{"source":"linkedin_lt","found":400}]"#;

    let fill = Instant::now();
    for run in 0..RUNS {
        let started = format!("2026-{:02}-{:02} 08:00", 1 + run / 28 % 12, 1 + run % 28);
        let id = store.create_run(&started, "lt,eu").unwrap();
        let picked: Vec<usize> = (0..PER_RUN).map(|k| (run * STEP + k) % JOBS).collect();
        let jobs: Vec<JobRow<'_>> = picked
            .iter()
            .map(|&i| JobRow {
                id: &ids[i],
                site: "cvbankas",
                url: &urls[i],
                title: &titles[i],
                company: "Example UAB",
                details: "Vilnius · Hybrid",
                description: (i % 2 == 0).then_some(desc.as_str()),
                salary_json: (i % 3 == 0).then_some(r#"{"min":3000,"max":4500}"#),
                apply_url: (i % 4 == 0).then_some("https://www.cvbankas.lt/kandidatuoti-1"),
            })
            .collect();
        let results: Vec<ResultRow<'_>> = picked
            .iter()
            .enumerate()
            .map(|(k, &i)| {
                let shown = (i * 7 + run) % 5 < 2; // about 40 % shown
                ResultRow {
                    job_id: &ids[i],
                    score: ((i * 37 + run) % 1000) as f64 / 1000.0,
                    fit: ((i * 13) % 1000) as f64 / 1000.0,
                    sal_lo: (i % 3 == 0).then_some(3000),
                    sal_hi: (i % 3 == 0).then_some(4500),
                    sal_net: (i % 3 == 0).then_some(false),
                    shown,
                    is_new: k >= PER_RUN - STEP,
                    drop_reason: (!shown).then_some("below threshold"),
                    region: "lt",
                    geo: "Vilnius",
                    analysis_json: analysis,
                }
            })
            .collect();
        let finished = format!("{started}:30");
        store
            .save_run(&RunSave {
                run_id: id,
                finished: &finished,
                jobs: &jobs,
                results: &results,
                stats_json: r#"{"found":1500}"#,
                sources_json: sources,
            })
            .unwrap();
    }
    println!("fill: {:.1} s", fill.elapsed().as_secs_f64());

    let latest = store.latest_done_run().unwrap().expect("runs exist");
    let mut slow = Vec::new();
    let mut check = |name: &str, d: Duration| {
        if d > LIMIT {
            slow.push(format!("{name}: {} ms", d.as_millis()));
        }
    };
    let (d, s) = timed("summary", || store.summary().unwrap());
    check("summary", d);
    assert_eq!(s.totals.runs_total, RUNS as i64);
    let (d, c) = timed("chart", || store.chart().unwrap());
    check("chart", d);
    assert_eq!(c.len(), 20);
    let (d, _) = timed("latest_done_run", || store.latest_done_run().unwrap());
    check("latest_done_run", d);
    let (d, _) = timed("get_run", || store.get_run(latest).unwrap());
    check("get_run", d);
    let (d, r) = timed("run_results", || store.run_results(latest).unwrap());
    check("run_results", d);
    assert!(!r.is_empty());
    let (d, a) = timed("run_all_results", || store.run_all_results(latest).unwrap());
    check("run_all_results", d);
    assert_eq!(a.len(), PER_RUN);
    let (d, j) = timed("run_jobs", || store.run_jobs(latest).unwrap());
    check("run_jobs", d);
    assert_eq!(j.len(), PER_RUN);
    let (d, h) = timed("history", || store.history().unwrap());
    check("history", d);
    println!("history rows: {}", h.len());
    assert!(h.len() > 10_000, "history covers most jobs");
    // Favourites and the archive (D63): every 50th job a favourite, then
    // everything else archived.
    for id in ids.iter().step_by(50) {
        store.set_favourite(id, true).unwrap();
    }
    let (d, f) = timed("favourites", || store.favourites().unwrap());
    check("favourites", d);
    assert!(!f.is_empty());
    let t = Instant::now();
    let n = store.archive_old("9999", "2027-01-01T00:00:00").unwrap();
    println!("{:<18} {:>7.1} ms", "archive_old", t.elapsed().as_secs_f64() * 1000.0);
    check("archive_old", t.elapsed());
    assert!(n > 10_000);
    let (d, ar) = timed("archive", || store.archive().unwrap());
    check("archive", d);
    assert_eq!(ar.len(), n);
    let (d, _) = timed("summary (marks)", || store.summary().unwrap());
    check("summary (marks)", d);
    // Read once per scan, before collecting (not on screen); reported, same target.
    let (d, k) = timed("known_jobs", || store.known_jobs().unwrap());
    check("known_jobs", d);
    assert_eq!(k.len(), JOBS);
    let (d, _) = timed("cached_details", || store.cached_details().unwrap());
    check("cached_details", d);

    assert!(slow.is_empty(), "over 200 ms: {slow:?}");
}
