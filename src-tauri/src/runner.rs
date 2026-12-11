//! One scan with the real network, shared by the window and the headless
//! CLI / scheduled run (plan 8.1): config → polite clients (main + SSRF-guarded
//! portal client, one limiter and cooldown store) → sources → `run_scan`;
//! then the reports. Every progress line goes to one [`Sink`].

use crate::commands::CmdError;
use jf_core::config::Config;
use jf_engine::report::write_run_reports;
use jf_engine::scan::{ScanEnv, ScanEvent, ScanOutcome, run_scan};
use jf_net::clamp::{RateSettings, clamp_rate};
use jf_net::clock::Clock;
use jf_net::cooldown::CooldownStore;
use jf_net::events::{NetEvent, NetLog};
use jf_net::fetch::ReqwestFetcher;
use jf_net::limiter::{Limiter, RandomJitter};
use jf_net::retry::PoliteClient;
use jf_net::robots::RobotsChecker;
use jf_net::ssrf::SystemResolver;
use jf_platform::constants::{COOLDOWN_FILE, SCAN_LOCK_FILE};
use jf_sources::portal::portal_sources;
use jf_store::Store;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Where progress events go.
pub type Sink = Arc<dyn Fn(ScanEvent) + Send + Sync>;

/// The network side of one scan or portal test: main client, SSRF-guarded
/// portal client (same limiter and cooldowns, so per-host politeness holds
/// across both) and the portal robots.txt checker.
pub struct Clients {
    /// Built-in sources.
    pub client: PoliteClient,
    /// Own portals.
    pub portal_client: Arc<PoliteClient>,
    /// robots.txt for own portals.
    pub portal_robots: Arc<RobotsChecker>,
}

/// Build the clients from the config (rates clamped to the defaults; clamp
/// warnings and network events go to `sink`).
pub fn clients(cfg: &Config, data_dir: &Path, clock: Arc<dyn Clock>, sink: &Sink) -> Result<Clients, CmdError> {
    let clamped = clamp_rate(&RateSettings {
        interval_seconds: cfg.rate.interval_seconds,
        per_host: cfg.rate.per_host.clone(),
        jitter: cfg.rate.jitter,
        max_retries: cfg.rate.max_retries,
        cooldown_hours: cfg.rate.cooldown_hours,
        delay_seconds: cfg.delay_seconds,
    });
    let offset = *chrono::Local::now().offset();
    for w in &clamped.warnings {
        sink(ScanEvent::Log(w.line(offset)));
    }
    let fetcher = ReqwestFetcher::new().map_err(|e| CmdError::new(e.code(), e))?;
    let limiter = Arc::new(Limiter::new(clamped.limits, Arc::clone(&clock), Arc::new(RandomJitter)));
    let cooldowns = Arc::new(CooldownStore::load(data_dir.join(COOLDOWN_FILE), clock.wall()));
    let net_log: NetLog = {
        let sink = Arc::clone(sink);
        Arc::new(move |e: NetEvent| sink(ScanEvent::Log(e.line(offset))))
    };
    let client = PoliteClient::new(
        Arc::new(fetcher),
        Arc::clone(&limiter),
        Arc::clone(&clock),
        clamped.policy,
    )
    .with_cooldowns(Arc::clone(&cooldowns))
    .with_log(Arc::clone(&net_log));
    let portal_fetcher =
        ReqwestFetcher::for_portals(Arc::new(SystemResolver)).map_err(|e| CmdError::new(e.code(), e))?;
    let portal_client = Arc::new(
        PoliteClient::new(Arc::new(portal_fetcher), limiter, clock, clamped.policy)
            .with_cooldowns(cooldowns)
            .with_log(net_log),
    );
    let portal_robots = Arc::new(RobotsChecker::new(Arc::clone(&portal_client)));
    Ok(Clients {
        client,
        portal_client,
        portal_robots,
    })
}

/// Build the clients and sources from the config and run one scan.
pub async fn scan_job(
    cfg: &Config,
    data_dir: &Path,
    store: &Mutex<Store>,
    clock: Arc<dyn Clock>,
    sink: Sink,
) -> Result<ScanOutcome, CmdError> {
    let emit = |e: ScanEvent| sink(e);
    let Clients {
        client,
        portal_client,
        portal_robots,
    } = clients(cfg, data_dir, Arc::clone(&clock), &sink)?;
    let mut sources = jf_sources::sites::built_in(cfg);
    sources.extend(portal_sources(&cfg.custom_sources, &portal_client, &portal_robots));
    let lock_path = data_dir.join(SCAN_LOCK_FILE);
    let env = ScanEnv {
        store,
        client: &client,
        clock: clock.as_ref(),
        sources: &sources,
        portal_client: Some(&portal_client),
        portal_robots: Some(&portal_robots),
        lock_path: &lock_path,
    };
    run_scan(cfg, env, &emit).await.map_err(|e| CmdError::new(e.code(), e))
}

/// Run a scan, write its reports and archive old ads (a failure of either
/// is only a log line).
pub async fn scan_and_report(
    cfg: &Config,
    data_dir: &Path,
    store: &Mutex<Store>,
    clock: Arc<dyn Clock>,
    sink: Sink,
) -> Result<ScanOutcome, CmdError> {
    let now = clock.wall().with_timezone(&chrono::Local).naive_local();
    let out = scan_job(cfg, data_dir, store, clock, Arc::clone(&sink)).await?;
    if let Err(e) = write_run_reports(data_dir, store, out.run_id, cfg) {
        sink(ScanEvent::Log(format!("⚠ report: {}", e.code())));
    }
    match crate::api_marks::archive_due(store, now) {
        Ok(0) => {}
        Ok(n) => sink(ScanEvent::Log(format!("🗄 archived {n} old job ads"))),
        Err(e) => sink(ScanEvent::Log(format!("⚠ archive: {}", e.code))),
    }
    Ok(out)
}
