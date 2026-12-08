//! Command line (spec §12, plan 8.1). One binary: no arguments → the
//! window; otherwise
//!
//! ```text
//! jobfinder scan [--no-open] [--scheduled]   headless scan (the schedule uses it)
//! jobfinder --get <dotted.path>              print a setting (JSON unless a string)
//! jobfinder --set <path=value> [--set …]     change settings (JSON value, else string)
//! ```
//!
//! `JOBFINDER_HOME` overrides the data folder. Parsing is pure and tested;
//! the run functions print to stdout/stderr and return the exit code.

use crate::logging::Logger;
use crate::runner::{Sink, scan_and_report};
use clap::{Parser, Subcommand};
use jf_core::overrides::{Overrides, parse_set_value};
use jf_core::settings::validate_config;
use jf_engine::lock::ScanLock;
use jf_engine::progress::Progress;
use jf_engine::report::{lang_code, notification_text};
use jf_engine::scan::ScanEvent;
use jf_net::clock::{Clock, SystemClock};
use jf_platform::constants::{CONFIG_FILE, DB_FILE, LATEST_REPORT, REPORTS_DIR, SCAN_LOCK_FILE, SCAN_STATE_FILE};
use jf_platform::data_dir::Os;
use jf_platform::open::{Openable, open_command};
use jf_store::Store;
use serde_json::Value;
use std::ffi::OsString;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// The parsed command line.
#[derive(Debug, Parser, PartialEq, Eq)]
#[command(name = "jobfinder", version, about = "JobFinder: job search matched to your CV")]
struct Args {
    /// Print a setting.
    #[arg(long = "get", value_name = "PATH")]
    get: Vec<String>,
    /// Change a setting: `path=value` (can repeat).
    #[arg(long = "set", value_name = "PATH=VALUE")]
    set: Vec<String>,
    /// A subcommand.
    #[command(subcommand)]
    command: Option<Command>,
}

/// Subcommands.
#[derive(Debug, Subcommand, PartialEq, Eq)]
enum Command {
    /// Run a scan without the window.
    Scan {
        /// Do not open the HTML report afterwards.
        #[arg(long)]
        no_open: bool,
        /// Started by the daily schedule.
        #[arg(long)]
        scheduled: bool,
    },
}

/// What to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Mode {
    /// Open the window.
    Gui,
    /// Headless scan.
    Scan {
        /// Open the report afterwards.
        open: bool,
        /// Started by the schedule.
        scheduled: bool,
    },
    /// Settings: apply `set` (in order), then print `get`.
    Settings {
        /// Paths to print.
        get: Vec<String>,
        /// Paths and values to set.
        set: Vec<(String, Value)>,
    },
}

/// Parse the arguments (program name first). No arguments, or only the
/// `-psn_…` process id old macOS adds when started from Finder → the window.
/// `Err` carries clap's message (help and version too) and exit code.
pub fn parse(args: &[OsString]) -> Result<Mode, (String, i32)> {
    let rest: Vec<&OsString> = args
        .iter()
        .skip(1)
        .filter(|a| !a.to_string_lossy().starts_with("-psn_"))
        .collect();
    if rest.is_empty() {
        return Ok(Mode::Gui);
    }
    let parsed = Args::try_parse_from(args.iter().filter(|a| !a.to_string_lossy().starts_with("-psn_")))
        .map_err(|e| (e.to_string(), e.exit_code()))?;
    match parsed.command {
        Some(Command::Scan { no_open, scheduled }) => {
            if !parsed.get.is_empty() || !parsed.set.is_empty() {
                return Err(("scan cannot be combined with --get/--set\n".into(), 2));
            }
            Ok(Mode::Scan {
                open: !no_open,
                scheduled,
            })
        }
        None => {
            let mut set = Vec::new();
            for item in parsed.set {
                let Some((path, value)) = item.split_once('=') else {
                    return Err((format!("--set needs path=value, got: {item}\n"), 2));
                };
                if path.trim().is_empty() {
                    return Err((format!("--set needs a path, got: {item}\n"), 2));
                }
                set.push((path.trim().to_string(), parse_set_value(value)));
            }
            Ok(Mode::Settings { get: parsed.get, set })
        }
    }
}

/// A dotted path in a JSON value (numeric segments index arrays).
fn walk<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(v, |cur, seg| match cur {
        Value::Array(a) => a.get(seg.parse::<usize>().ok()?),
        other => other.get(seg),
    })
}

/// Apply `set` to `config.json` (top-level key must exist; the result must
/// deserialise and pass `validate_config` before it is saved), then return the
/// `get` values, one line each (strings bare, the rest JSON).
pub fn settings(config: &Path, get: &[String], set: &[(String, Value)]) -> Result<Vec<String>, String> {
    let mut o = Overrides::load(config).map_err(|e| format!("CONFIG_ERROR: {e}"))?;
    if !set.is_empty() {
        let defaults = serde_json::to_value(jf_core::config::Config::default()).unwrap_or(Value::Null);
        for (path, value) in set {
            // The top-level key must exist; below it maps take new keys
            // (e.g. `skill_groups.<group>`), and the typed config checks the rest.
            let top = path.split('.').next().unwrap_or_default();
            if defaults.get(top).is_none() {
                return Err(format!("UNKNOWN_KEY: {path}"));
            }
            o.set(path, value.clone()).map_err(|e| format!("BAD_PATH: {e}"))?;
        }
        let cfg = o.config().map_err(|e| format!("INVALID_VALUE: {e}"))?;
        validate_config(&cfg).map_err(|e| format!("{}: {e}", e.code()))?;
        o.save(config).map_err(|e| format!("CONFIG_ERROR: {e}"))?;
    }
    let merged = o.merged().map_err(|e| format!("CONFIG_ERROR: {e}"))?;
    get.iter()
        .map(|path| match walk(&merged, path) {
            Some(Value::String(s)) => Ok(s.clone()),
            Some(v) => Ok(v.to_string()),
            None => Err(format!("UNKNOWN_KEY: {path}")),
        })
        .collect()
}

/// Run the settings mode; returns the exit code.
pub fn run_settings(data_dir: &Path, get: &[String], set: &[(String, Value)]) -> i32 {
    match settings(&data_dir.join(CONFIG_FILE), get, set) {
        Ok(lines) => {
            for l in lines {
                println!("{l}");
            }
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// Run a headless scan; returns the exit code. Prints progress lines, writes
/// `scan_state.json` and `logs/scan.log`, writes the reports and opens the
/// latest one unless `open` is false.
pub fn run_scan(data_dir: &Path, open: bool, scheduled: bool) -> i32 {
    let log = Logger::new(data_dir);
    log.app(&format!("headless scan started (scheduled: {scheduled})"));
    let cfg = match Overrides::load(&data_dir.join(CONFIG_FILE)).and_then(|o| o.config()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("CONFIG_ERROR: {e}");
            log.app("CONFIG_ERROR");
            return 1;
        }
    };
    let mut store = match Store::open(&data_dir.join(DB_FILE)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{}: {e}", e.code());
            log.app(e.code());
            return 1;
        }
    };
    if !ScanLock::is_held(&data_dir.join(SCAN_LOCK_FILE)) {
        let _ = store.mark_interrupted();
    }
    let store = Mutex::new(store);
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let progress = Arc::new(Progress::new(Arc::clone(&clock), Some(data_dir.join(SCAN_STATE_FILE))));
    let sink: Sink = {
        let (progress, log) = (Arc::clone(&progress), log.clone());
        Arc::new(move |e: ScanEvent| {
            progress.on(&e);
            if let ScanEvent::Log(line) = &e {
                println!("{line}");
                log.scan(line);
            }
        })
    };
    let result = tauri::async_runtime::block_on(scan_and_report(&cfg, data_dir, &store, clock, sink));
    progress.finish();
    match result {
        Ok(out) => {
            let text = notification_text(lang_code(&cfg), out.stats.shown, out.stats.new);
            println!("{text}");
            log.app(&format!("headless scan done: run {}", out.run_id));
            if open {
                let report = data_dir.join(REPORTS_DIR).join(LATEST_REPORT);
                let (program, args) = open_command(Os::current(), &Openable::Path(report));
                let _ = std::process::Command::new(program).args(args).spawn();
            }
            0
        }
        Err(e) => {
            eprintln!("{}: {}", e.code, e.detail);
            log.app(&format!("headless scan failed: {}", e.code));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// Parse a command line given as words.
    fn p(words: &[&str]) -> Result<Mode, (String, i32)> {
        let args: Vec<OsString> = std::iter::once("jobfinder")
            .chain(words.iter().copied())
            .map(OsString::from)
            .collect();
        parse(&args)
    }

    #[test]
    fn parsing() {
        assert_eq!(p(&[]), Ok(Mode::Gui));
        assert_eq!(p(&["-psn_0_12345"]), Ok(Mode::Gui));
        assert_eq!(
            p(&["scan"]),
            Ok(Mode::Scan {
                open: true,
                scheduled: false
            })
        );
        assert_eq!(
            p(&["scan", "--no-open", "--scheduled"]),
            Ok(Mode::Scan {
                open: false,
                scheduled: true
            })
        );
        assert_eq!(
            p(&["--get", "salary.min"]),
            Ok(Mode::Settings {
                get: vec!["salary.min".into()],
                set: vec![]
            })
        );
        assert_eq!(
            p(&[
                "--set",
                "salary.min=3000",
                "--set",
                "linkedin_location=Lithuania",
                "--set",
                "keywords=[\"pm\"]"
            ]),
            Ok(Mode::Settings {
                get: vec![],
                set: vec![
                    ("salary.min".into(), serde_json::json!(3000)),
                    ("linkedin_location".into(), serde_json::json!("Lithuania")),
                    ("keywords".into(), serde_json::json!(["pm"])),
                ]
            })
        );
        assert_eq!(
            p(&["--set", "a=b=c"]).unwrap(),
            Mode::Settings {
                get: vec![],
                set: vec![("a".into(), "b=c".into())]
            }
        );
        assert_eq!(p(&["--set", "nokey"]).unwrap_err().1, 2);
        assert_eq!(p(&["--set", "=1"]).unwrap_err().1, 2);
        assert_eq!(p(&["scan", "--get", "x"]).unwrap_err().1, 2);
        assert_eq!(p(&["frobnicate"]).unwrap_err().1, 2);
        assert_eq!(p(&["--help"]).unwrap_err().1, 0);
    }

    #[test]
    fn get_set_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.json");
        let got = settings(
            &config,
            &["salary.min".into(), "linkedin_location".into(), "regions".into()],
            &[],
        )
        .unwrap();
        assert_eq!(got, ["0.0", "Lithuania", "[\"lt\",\"eu\"]"]);
        assert!(!config.exists(), "--get alone writes nothing");
        let set = vec![
            ("salary.min".to_string(), serde_json::json!(3000)),
            ("keywords".to_string(), serde_json::json!(["project manager"])),
        ];
        assert_eq!(
            settings(&config, &["salary.min".into(), "keywords.0".into()], &set).unwrap(),
            ["3000", "project manager"]
        );
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
        assert_eq!(
            saved,
            serde_json::json!({"salary": {"min": 3000}, "keywords": ["project manager"]}),
            "only overrides"
        );
        // Errors leave the file unchanged.
        let before = std::fs::read_to_string(&config).unwrap();
        assert!(
            settings(&config, &[], &[("salary.min".into(), "lots".into())])
                .unwrap_err()
                .starts_with("INVALID_VALUE")
        );
        assert!(settings(&config, &[], &[("regions".into(), serde_json::json!([]))]).is_err());
        assert!(
            settings(&config, &[], &[("no_such.key".into(), serde_json::json!(1))])
                .unwrap_err()
                .starts_with("UNKNOWN_KEY")
        );
        assert_eq!(std::fs::read_to_string(&config).unwrap(), before);
        assert!(
            settings(&config, &["nope".into()], &[])
                .unwrap_err()
                .starts_with("UNKNOWN_KEY")
        );
    }
}
