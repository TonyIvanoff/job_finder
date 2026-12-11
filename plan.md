# JobFinder — Plan

Spec: `spec/` ("§N" = `spec/NN-*.md`). Rules: `CLAUDE.md`. One task at a time; when done, delete it and add one
line to **Status**. A phase is done when its tasks are gone and its acceptance holds.

## Decisions
- D1 Rust workspace of focused crates; pure logic apart from I/O.
- D2 Tauri 2 + Svelte 5 + TS + Vite. IPC = Tauri commands + events; UI also polls (1.5 s scanning / 10 s idle).
- D3 Close/quit while scanning is blocked (window stays, shows progress); idle close quits. No hide-to-tray.
- D4 No data import; data folder `JobFinder`. Legacy Russian→key mapping (§11.6) dropped.
- D5 Repo https://github.com/TonyIvanoff/job_finder.
- D6 `.doc` rejected ("save as DOCX/PDF"). D7 OCR later. D8 v1 unsigned. D9 updater after v1. D10 semantic match later.
- D12 Scheduled run with GUI open is forwarded via single-instance (args reach the callback — verified).
- D13 Window geometry in our own `window.json`. D14 query parser only in Rust. D15 chart = hand-written SVG.
- D16 Names in one constants module (product, id `app.jobfinder.desktop`, env `JOBFINDER_HOME`).
- D17 PDF: pdf-extract 0.12 + lopdf 0.39 (handles AESV2); adjacent runs may concatenate — parser must cope.
- D18 tauri 2.11.6: `prevent_close` on `CloseRequested` blocks quit; `setup` takes 1 arg, `run` callback 2.
- D19 Headless notifications: notify-rust; GUI: notification plugin.
- D20 Tray optional. D21 Webview data: macOS clear via `clear_all_browsing_data()`; Windows deferred deletion.
- D24 Small numbered tasks. D25 Gates run locally; `ci.yml` is manual-only.
- D26 rustls with `ring` provider (deprecated only for no post-quantum; aws-lc-rs needs a C build).
- D27 All code written from scratch from the spec; no other project is consulted. Data/strings the spec says to
  "copy from" old files are authored by us.
- D28 **Mac first.** Build and test on macOS only. Windows/Linux testing happens after the Mac app is complete
  (Phase 12), on those machines, by the user. Keep OS-specific code testable via pure builders.
- D29 Spec split into `spec/NN-*.md` (one per §, old-app pointers removed); data the old spec only pointed to
  is authored into `spec/07a-cv-data.md` (task 5.0).
- D30 Thin Mac slice first (M1–M4 after P3): one LT + one EU source end to end in a bare window, then breadth.
- D31 Fixtures come from real pages captured once by the user with a dev-only tool (4.0), then anonymised.
- D32 i18n strings are added with each UI piece; the key-parity test exists from M4 on.
- D33 Captures (2026-12-08) showed cvonline is now a Next.js page (jobs in `__NEXT_DATA__`, detail
  `/lt/vacancy/{id}`) and Himalayas job pages are bot-protected (API has the description); §3.1 updated.
- D34 Lithuanian CVs: title queries get an English twin via an LT→EN role map (§7a), since EU boards search
  in English. Spec §7.2 to note it in 5.0.
- D35 Himalayas location: countries, else time zones as `UTC+n` (not "Worldwide (…)", which would make
  any time-zone-limited job look EU-eligible), else "Worldwide".
- D36 cvonline listing JSON carries the full description (`positionContent`) → no detail fetch. WWR is parsed
  with quick-xml (its `<region>` element is not exposed by feed-rs); feed-rs stays for custom portals (4.4).
- D37 Detail pages: microdata `JobPosting` (cvbankas) is read after JSON-LD; the text fallback uses `<main>`
  when present (job headers live in a `<header>` inside it, cv.lt). JSON-LD is parsed leniently (entity-escaped
  script on cvonline, raw newlines on WWR).
- D38 Portal jobs use source key `custom_<id>`. Link detection keeps groups with ≥3 links, then takes the best
  score. Portal error codes: BAD_URL, ROBOTS_BLOCKED, NO_JOBS_FOUND, LOAD_ERROR, NOT_TESTED, TOO_MANY_PORTALS,
  PORTAL_EXISTS, PATTERN_TOO_LONG (i18n with the UI, 9.3). The `portal_*` Tauri commands come in 8.2 (they need
  config saving and the last-tested URL in AppState); the logic is in `jf_sources::portal`.
- D39 CV extraction: pdf-extract (lopdf only through it; it decrypts with an empty password; panics caught),
  zip with deflate only, own RTF stripper with code pages via encoding_rs. Codes: UNSUPPORTED_FORMAT,
  DOC_UNSUPPORTED, EMPTY_FILE, TOO_LARGE, SCANNED_OR_EMPTY, CV_UNREADABLE. Sample CV (fictional) in
  `fixtures/cv/`; DOCX/ODT/RTF/DOC made with macOS `textutil`, PDF with `cupsfilter`. Reset (7.4) must cover `cv/`.
- D40 CV parser choices beyond §7.2: year ranges inside an Education section are not experience; a title keeps 3
  words when the two before the role noun are a taxonomy term ("service desk lead"); Lithuanian titles = role stem
  + ≤3-letter ending (not `vadovavimas`) with genitive/acronym modifiers; a lone role noun counts only at a line
  start; "Head of X" titles; English twins live in `CvProfile.query_twins`.
- D41 Profile patch: basic-level languages count as not known (no bonus, still penalised); a second "Apply" keeps
  the first `config.backup.json`, so "Restore" returns to the settings from before any CV. New config key
  `keyword_twins` (LT query → EN twin, replaces wholesale); routing by source region is part of 6.2.
- D42 No separate `ScanContext` type: `run_scan` + `ScanEnv` (from M2) already hold the 6.1 pieces. LinkedIn
  (LT too) searches the English twins, like the EU boards; LT sites and portals of region LT use the LT queries.
  Portal detail pages go through the portal client + the shared robots checker (`ScanEnv.portal_*`).
- D43 `scan_state.json` is written only after the run starts (lock held), at most once a second (phase changes
  at once), via `.json.tmp` + rename, and removed when the scan ends; a scan refused at the lock never touches
  another scan's file. Reset must also remove a leftover `scan_state.json.tmp`.
- D44 Re-score uses the last completed *scan*: if the last done run is a re-score, follow `stats.rescore_of`
  back, so jobs cut by one re-score's stop words return when they are relaxed. It copies that scan's per-source
  status, keeps "new" for jobs new in that scan, and takes the scan lock (refused while scanning).
- D45 Reports: one pair per day (`jobs_<YYYY-MM-DD>`; a later scan that day replaces it) + `latest.html`, written
  via `.tmp` + rename (reset covers `reports/`). CSV score/fit as 0–100, lists joined with "; ", cells starting
  with = + - @ get a leading ' (formula injection). HTML is standalone with its own CSP meta (no scripts), only
  http(s) links, in the UI language. The app writes reports after each scan (failure = log line only); the CLI
  must do the same (P8). Sending the notification is P9; 6.5 gives only its text.
- D46 Scheduler: the time lives only in the OS scheduler and is read back (plist / timer / `schtasks /Query /XML`
  / tagged crontab line). Plans are pure `Step` lists (write/remove/run/crontab) run by `run_steps`. Self-repair =
  installed exe ≠ current exe → reinstall at the same time (called at startup in 8.1). `JOBFINDER_HOME` is passed
  on by launchd/systemd/cron, not by Windows (dev-only variable). Linux: systemd if `systemctl --user` answers,
  else cron. The `#[cfg(windows)]` no-window flag is unbuilt until Phase 12.
- D47 `open_target` kinds: `url`, `data_folder`, `report` (reports/latest.html), `config`; the page never sends a
  path. "Open config" creates `config.json` as `{}` if missing (no overrides = same settings) instead of
  NOT_FOUND. Checks live in `jf_platform::open` (shared with the CLI, which opens via `open_command`).
- D48 Reset core in `jf_platform::reset`: `reset_all(data_dir, outside, hooks, typed, word)` empties the whole data
  folder (so every artifact is covered), removes web-view data outside it (`webview_dirs`), calls `ResetHooks`
  in order (schedule → logging → database → … → memory), recreates the folder and verifies (remaining paths,
  schedule left); errors collected, not fatal. `ARTIFACTS` + `is_known_artifact` back a completeness test in
  jf-engine (scan + reports + progress + CV apply). Confirm word in i18n `reset.confirm_word`, case-insensitive.
  No old-version folders exist yet (first version). App wiring (`reset_all` command) is P8.
- D49 CLI (clap): no args or only `-psn_…` → window; otherwise strict parsing (typos exit 2, never open the
  window). `--set`: top-level key must exist, value JSON-else-string, whole config must deserialise and pass
  `validate_config` before saving (nothing saved on error); `--get` walks the merged settings. Headless scan =
  `runner::scan_and_report` (shared with the window), prints progress lines + the notification text, writes
  `scan_state.json`, `logs/scan.log`, reports, opens `latest.html` unless `--no-open`. Logs: own tiny logger,
  timestamped lines, rotate at 1 MB to `.1`. Still for 8.3: `--scheduled` handoff to a running window, the
  system notification, window geometry, Windows `AttachConsole`.
- D50 Commands split by area (`api_settings`, `api_cv`, `api_portals`, `api_runs`; logic as plain functions over
  the data folder, tested without a window). `save_settings` = whitelist → leaf sets → typed config → value rules,
  saved only if all pass. CV text never leaves `jf-cv` (views carry only parsed facts); `cv_upload_path` checks
  size before reading. `portal_add` accepts only the URL that last passed `portal_test`; testing is refused while
  scanning (separate limiter). `rescore_start` ends with `scan://finished`. `export_view` writes
  `reports/export_run<N>.{csv,json}`. `reset_all` clears the live web view's browsing data, swaps the DB for an
  in-memory one during deletion, then reopens a fresh DB and logs. CSP was already strict (P0). Translations for
  the new error codes come with the UI screens (P9); the fallback shows the code.
- D51 Launch: the main window starts hidden (`visible: false`) and is shown after geometry restore. `scan
  --scheduled` runs through the Tauri builder so single-instance can hand it to an open window (which starts the
  scan and shows progress); otherwise it scans hidden (macOS: Accessory policy, no Dock icon) and exits — unless
  the user opens the window meanwhile. Exit code of the hidden run is always 0 (Tauri drops it; launchd ignores
  it). Notifications via the notification plugin in both cases (D19's notify-rust not needed). Quit paths: our
  own Quit item (⌘Q) and tray Quit → `request_quit`; `ExitRequested` without a code waits for a running scan.
  Tray built in code (Scan now, Show window, Quit); menus per §11.5 rebuilt on language change; UI-handled items
  arrive as `ui://menu-action`, failures as `ui://error`, language as `ui://lang`. `window.json` saved on close /
  quit, restored only if on a monitor, never below the window minimum.
- D52 UI foundation: `api.ts` (typed command + event wrappers over a swappable `Backend`; Tauri loaded lazily),
  one rune store `app` (`store.svelte.ts`: data, scan state, polling 1.5 s / 10 s, tab, language, menu actions;
  NO_KEYWORDS → Profile tab), toasts (`toast-store.svelte.ts`; not `toasts.svelte.ts`, which clashes with
  `Toasts.svelte` on case-insensitive macOS), `Tabs.svelte` (WAI-ARIA tabs, roving tabindex), theme variables
  with a contrast test (all text pairs ≥ 4.5:1, light and dark). Language buttons EN/LT/RU replace the select.
  Vitest uses Svelte's browser build and processes `app.css` for the theme test.
- D53 Tabs: result rows carry `geo`, seen dates and the parsed analysis (`AnalysisView`); `SummaryView.zero_sources`
  = sources with 0 found in each of the last 3 completed non-rescore scans (§16 warning); `AppInfo.dataDir`.
  Stored flags/groups translated in the UI (`card.flag_*`, `card.red_flag.*`, `groups.*` if present; else
  shown as stored). Built-in source labels in `jobs.ts` `SITES`. CV: native dialog (`@tauri-apps/plugin-dialog`)
  + window drop (paths → `cv_upload_path`, only while the Profile tab is open) + file input fallback
  (bytes). Query fields preview via `parse_queries` (Rust) and save its items. Salary target raised to the
  minimum on save. Reset uses a `<dialog>`; gating = Rust `confirm_ok` rule. Error texts for all backend codes.
- D54 Browser dev: `npm run dev` without a Tauri host uses `lib/mock.ts` (in-memory, invented data, simulated
  scan; `?empty` = empty profile); imported only under `import.meta.env.DEV`, absent from the build (checked).
  Same mock drives App.test.ts. `<html lang>` follows the language. CV bytes read via FileReader (jsdom has no
  `File.arrayBuffer`). Results has the optional Export CSV/JSON (§10) → `reports/export_run<N>.*` (in reset).
- D55 A11y: axe-core (dev) runs over all six tabs on the mock, with data and empty (contrast rule off; covered
  by theme.test.ts incl. focus ring ≥ 3:1). Hidden h2 per tab; persistent live region for toasts (errors
  `role=alert`); skip link → `main#main`; language buttons carry `lang` + own-language name; decorative
  emoji `aria-hidden`; job-card tags spelled out ("matched: …", "missing: …", "warning: …", "your skill: …");
  reset `<dialog>` (native focus trap, Esc) focuses the word field and returns focus; global reduced motion.
- D56 macOS bundle: targets `app,dmg` (`cargo tauri build --bundles app,dmg`), min macOS 11, ad-hoc signature
  (`signingIdentity "-"`, needed for arm64 launch; real signing/notarization later, D8). Build is arm64 only for
  now (universal/x86 in 11.2 CI). `@tauri-apps/plugin-dialog` pinned `~2.7` to match the Rust crate (held at
  2.7 by Rust 1.85); the CLI refuses mismatched minors.
- D57 Release: `.github/workflows/release.yml` on tag `v*` (or manual with `tag`): version check → draft release
  (gh CLI, no third-party release action) → per target build (macOS arm64 + x86_64 on macos-15; Win/Linux rows
  in 12.1) → `.dmg` + ditto `.app.zip` → size ≤20 MB → upload; then `SHA256SUMS.txt`. Checks live in
  `scripts/release-check.sh` (version: Cargo = ui = tag, CHANGELOG has `[X.Y.Z]`; size; sums), runnable locally.
  Signing secrets documented, unset (D8). README: Installing (unsigned launch) + Releasing.
- D58 Security review (12.2, OS-neutral part, on Mac): page capability cut to `core:event:allow-listen/unlisten`
  + `dialog:allow-open` (notifications, menus, tray, windows run in Rust; ACL only gates page IPC); guard tests
  in `src-tauri/src/security_tests.rs` (capability exact, one file; CSP strict, no globals, one window). MSRV
  1.85 → 1.89 to take zip 9 (DOCX reader: preallocation DoS) and rusqlite 0.43 (bundled SQLite CVE); `if let`
  chains from clippy. cargo audit: 0 vulnerabilities (unmaintained/unsound warnings only in Tauri's GTK/zbus
  Linux deps and plist's quick-xml 0.38, which reads only our own plists). vitest 3 → 4.1 (dev-only advisories);
  npm audit 0. No `{@html}`/innerHTML/eval; askama escaping on; open_target + SSRF tests present.
- D59 Layout (user request): on windows ≥700 px tall the page is a fixed column — header, stats/chart and tab
  row stay put, only the tab panel scrolls (`overflow-y: auto`); Results' filter/export bar and Profile's
  "apply" bar are sticky (`top: -1rem`, over the panel padding). Shorter windows fall back to page scroll so
  the list is never squeezed.
- D60 Performance (12.2): opt-in `crates/jf-store/tests/perf.rs` (`cargo test -p jf-store --release --test perf
  -- --ignored --nocapture`) fills 50k jobs / 500 runs × 1500 results via `save_run` and times every read
  query (best of 3, limit 200 ms). Before: summary 331 ms, history 1136 ms. Fix: schema v2 partial index
  `ix_results_shown(job_id, run_id) WHERE shown = 1`; `history` as one GROUP BY CTE instead of per-row
  subqueries. After (M-series, release): summary 6.5, history ~165 (50k rows), others ≤ 21 ms. UI draws long
  lists 100 cards at a time with "Show more" (`lib/Paged.svelte`, `PAGE`); filters search all rows.
- D61 Results / Full history split (user request): Results shows only the latest run's new jobs (`is_new`);
  none → "no new job ads" message + button to Full history. Full history groups each job under the run that
  first *showed* it (`min(run_id) WHERE shown = 1`, + that run's start), newest run first, best score inside;
  paging still 100 cards at a time across groups (heading counts include hidden cards). A job first collected
  hidden and shown later sits under the later run although it was not "new" there. history 172 ms at 50k.
- D62 UI scale + menu labels (user request): config key `ui_scale` (default 1.0, 0.85–1.25, whitelisted, checked in
  `validate_config`), saved by `set_ui_scale`. Scaling is CSS, not window zoom: `html { font-size: 16px ×
  --ui-scale }` and every page size is rem/em; the top bar (`TopBar.svelte`, labelled region) uses px only, so
  it never moves. (Window zoom `set_zoom` + a CSS counter-zoom on the bar was tried: the bar still resized in
  WKWebView and the slider jumped.) The page follows the slider live; the value is saved on pointerup / keyup
  (WebKit fires `change` on every drag step). Reset reloads settings → 100 %. Predefined Edit items (Undo…Select
  All) get i18n labels via `SystemItem::key`; the native menu bar does not scale (OS-drawn).
- D63 Favourites, status, archive, Apply (user request): schema v3 = `jobs.apply_url` + table `marks(job_id PK,
  favourite, status applied|rejected, status_at, archived_at)`; empty rows deleted. Apply link from APIs
  (Remote OK, Himalayas) and detail pages (LinkedIn `applyUrl`, else first short apply/send-CV link text,
  sign-up/auto-apply skipped; `parse_detail` takes the page URL); jobs whose detail page is cached get one only
  from an API. Apply button falls back to the ad URL (`ResultItem.apply_url` never empty). Archive = Full-history
  jobs (shown at least once) first seen > 90 days ago (`ARCHIVE_AFTER_DAYS`), not favourites; run after each
  scan (`runner::scan_and_report`, so CLI too) and at startup; favouriting un-archives. Clear archive deletes
  jobs + results + marks (refused while scanning; a still-listed ad would come back as new). Tabs Favourites/
  Archive reuse `HistoryTab` (`kind`), menu ⌘7/⌘8; marks update cards in place (no list reload, paging kept);
  stats cards favourites/applied/rejected. No new files → reset already covers it (inside `jobs.db`). Perf at
  50k: favourites 36 ms, archive_old 47 ms, archive list 196 ms (all 50k archived).
- D64 Age limit (user request: scans took 20 min): `max_age_days` (default 30, 0–365, whitelisted, Settings
  field). `Job.posted` from APIs/RSS/LinkedIn/cvonline; `age_in_text` reads "prieš N …" / lone ISO date
  from details (LT boards). Dropped right after stop words (not opened/analysed/stored; `cut_age`, Scans column).
  The user's 22-min scan was ~18 min LinkedIn 429 back-offs; LinkedIn already searches `f_TPR=r604800`
  (past week), so the limit mainly saves LT/cvonline detail pages. No early paging stop (LT boards take ~1 min).
- D65 LinkedIn detail cap 12 → 4 per LinkedIn source (`max_details_per_site` default): the user's scan spent
  ~18 of 22 min in LinkedIn 429 back-offs on detail pages. Fewer requests, same pauses; the rest is queued for
  later scans. Users with an override in `config.json` keep theirs.
- Open before release: final name/id, signing certs, license.

## Architecture
- One binary `jobfinder`: no args → GUI; `scan [--no-open] [--scheduled]`, `--get k`, `--set k=v` → CLI.
  `--scheduled` first tries the single-instance handoff. Windows CLI: `AttachConsole`.
- Crates: `jf-core` (pure logic) · `jf-store` (SQLite) · `jf-net` (fetch, limiter, cooldown, robots, SSRF) ·
  `jf-sources` (sources, parsers, custom portals) · `jf-cv` (extract, parse, profile patch) · `jf-engine`
  (pipeline, rescore, reports) · `jf-platform` (data dir, scheduler, open, reset) · `src-tauri` · `ui/`.
- Scan lock `scan.lock` (fs4, held for the whole scan, any process). While scanning, write `scan_state.json`
  (≤1/s, atomic) for other processes. Startup: mark `running` runs `interrupted` only if the lock is free.
- tokio runtime; one task per source; per-host limiter serialises a host; parsing in `spawn_blocking`;
  one SQLite connection per process.
- Close guard: `CloseRequested` + custom Quit + tray Quit + `ExitRequested` → one `request_quit()`; blocked while
  scanning, emits `ui://close-blocked`; toast when the scan ends. Results saved in one transaction.
- Data dir: macOS `~/Library/Application Support/JobFinder`, Windows `%APPDATA%\JobFinder`, Linux
  `$XDG_DATA_HOME/JobFinder`; `JOBFINDER_HOME` overrides. Extra files: `window.json`, `scan.lock`,
  `scan_state.json`, `logs/`, `webview/` — all covered by reset.
- Commands (main window only; types via serde + ts-rs): `app_info`, `get_summary`, `get_scan_state`,
  `get_results{run_id?}`, `get_history`, `get_settings`/`save_settings{patch}`, `parse_queries{text,max}`,
  `set_ui_lang`, `cv_get`, `cv_upload_path`, `cv_upload_bytes`, `cv_apply{edits}`, `cv_restore`, `scan_start`,
  `rescore_start`, `schedule_get`/`schedule_set`, `portals_list`/`portal_test`/`portal_add`/`portal_toggle`/
  `portal_delete`, `open_target{kind,url?}`, `export_view`, `reset_all{confirm_word}`, `set_favourite{job_id,on}`,
  `set_status{job_id,status?}`, `get_favourites`, `get_archive`, `clear_archive`.
  Events: `scan://progress`, `scan://finished`, `ui://close-blocked`, `ui://menu-action`.

## Status
- P0 done: workspace, `ui/` tooling, Tauri wired, i18n skeleton, constants, icons, manual CI, spikes (D17–D21).
- P1 done (`jf-core`, 126 tests): `config` (Config, deep_merge), `overrides` (config.json store, legacy keys,
  `parse_set_value`), `settings` (whitelist, validation codes), `text` (norm, has_term, has_term_cv, slug_words),
  `query` (split/parse/display), `salary` (parse, from_api, to_monthly_gross, filter, score), `location`
  (eu_eligibility, lt_location_score), `job` (JobText), `fit` (FitAnalyzer — build once per scan, analyze,
  quick_title_score, FitFlag), `rank` (ahp_weights, topsis_abs), `evaluate` (generic timestamp; caller passes
  window_start).
- P2 done (`jf-store`, 21 tests): open (WAL, migrations on user_version), close, ISO time helpers, schema v1,
  upsert_jobs, runs (create/finish/mark_interrupted), insert_results (+ `insert_results_on` for one transaction),
  queries (latest_done_run, get_run, run_results, summary, chart, history, known_jobs, cached_details, run_jobs).
- P3 done (`jf-net`, 59 tests): `clock` (Clock, SystemClock, FakeClock), `fetch` (Fetcher, ReqwestFetcher: OS
  trust store, desktop headers, timeouts, 10 MB cap; `for_portals` with SSRF guard), `limiter` (per-host pause +
  jitter, one in flight per host), `retry` (PoliteClient: back-off 30/90 s or Retry-After → cooldown),
  `cooldown` (cooldown.json), `events` (log lines), `clamp` (rate settings ≥ defaults), `robots` (RFC 9309, `*`),
  `ssrf` (public-only check, PublicOnlyDns, redirect hops).
- 4.0 done: `capture` + `anonymise` examples (jf-sources, dev-only); fixtures for all 10 sources captured
  2026-12-08 (keyword "manager"), cleaned to `fixtures/<site>/` (~1.6 MB). cvbankas details use microdata,
  cv.lt has no structured data (4.3 must handle both).
- M1 done (`jf-sources`, 17 tests + 2 snapshots): 4.1 `job` (Job builder, job_id/MD5, canonical_url, limits, slug
  title, JobSet), `source` (Source trait, CollectCtx, SourceStatus/State, fetch_page, collect_paged/collect_once
  with §4 paging stops), `html` (text_chunks[_skipping], html_to_text, fix_mojibake), sites `cvbankas` (skips the
  salary-calculator widget) + `remoteok` (repairs double-encoded UTF-8). RawSalary is serde (salary_json).
- M2 done (`jf-engine`, 5 tests): `lock` (ScanLock on `scan.lock`, fs4), `scan::run_scan` (NO_KEYWORDS → lock →
  run row → parallel collect → stop words → cached descriptions → evaluate → `Store::save_run`, one transaction;
  ScanEvent progress; RunStats). `Site::key` (jf-core); `save_run` + `upsert_jobs_on` (jf-store).
- M3 done (`src-tauri`, 5 tests; 7.1 `jf-platform::data_dir` pure builder + `resolve`, 4 tests): AppState (shared
  `Mutex<Store>`, ScanGuard), startup fix-up only when the lock is free, commands `app_info`, `get_scan_state`,
  `scan_start` (clamped rates, cooldowns, net log → `scan://progress`, `scan://finished`), `get_results`; close
  guard on CloseRequested + ExitRequested → `ui://close-blocked`. Scan holds the DB lock only at start and save.
- M4 done (`ui/`, vitest 12): App.svelte (Scan, phase + last log lines, results list, language switch,
  close-blocked notice), `format.ts` (salary/score/error code), i18n parity test; ts-rs bindings via
  `.cargo/config.toml` (`cargo test` writes `ui/src/lib/bindings/`, i64 as `number`); `open_target` kind `url`
  (http/https checked in Rust; opener plugin not exposed to the page); ESLint browser globals.
- 4.2 done (`jf-sources`, 39 tests + 10 snapshots): `card` (shared article-card parser), sites `cvmarket`, `cvlt`,
  `cvonline` (`__NEXT_DATA__`), `jobicy`, `himalayas` (D35), `wwr` (quick-xml, D36), `linkedin` (LT + EU,
  OR-groups); `collect_per_keyword`; `sites::built_in(cfg)` wired into `scan_start` (all 10 sources).
- 4.3 done (`jf-sources`, 44 tests): `detail` (parse_detail: LinkedIn block + criteria + salary, JSON-LD
  JobPosting incl. `@graph`/arrays/baseSalary, microdata, text fallback ≤12 000; detail_url, needs_detail; D37);
  `html::element_text` with skip list. Not yet called by the scan (stage ② is 6.2).
- 4.4 done (`jf-sources` 51 tests, `jf-engine` 13): `portal` (detect_job_links 6 steps, is_feed/parse_feed via
  feed-rs, parse_portal_page, test_portal with SSRF + robots, add_portal/new_portal_id, PortalSource +
  portal_sources; D38); hand-written `fixtures/portal/` (HTML, RSS, Atom); engine lets portal sources past the
  site filter; `scan_start` adds enabled portals over an SSRF-guarded client sharing limiter + cooldowns.
  quick-xml bumped to 0.42 (same as feed-rs).
- 5.1 done (`jf-cv`, 7 tests): `extract` (format_from_name, extract_cv: size/empty/≥200 chars, PDF, DOCX, ODT,
  RTF, TXT/MD with BOM/UTF-16; tidy), `store` (`cv/cv.<ext>`, only the latest; stored_cv); D39.
- 5.0 done (awaiting user review): `spec/07a-cv-data.md` — taxonomy, group→query map, 16 languages (language-form
  stems, not country names), cities, role nouns, title reduction words, C-level map, LT→EN role map; §7.2 notes D34.
- 5.2 done (`jf-cv` 14 tests; `jf-core::text::find_term_cv`): `data` (§7a constants + consistency test), `parse`
  (parse_cv: titles, skills, languages + basic, years, senior, city, queries ≤7, LT→EN twins; D40). §15 sample CV
  and an all-Lithuanian CV (`fixtures/cv/sample_lt.txt`) pass.
- 5.3 done (`jf-cv` 19 tests): `profile` (build_profile_patch §7.3 with optional ApplyEdits §7.4, CvState in
  `cv_profile.json`, apply_patch with backup, restore_backup → NO_BACKUP); config `keyword_twins`; constants
  `CV_PROFILE_FILE`, `CV_DIR`. **P5 done.**
- 6.1–6.2 done (`jf-engine` 16 tests): English-twin keywords for EU boards + LinkedIn (`english_keywords`), stage ②
  `pick_details` (quick title score, `max_details` + per-site caps, rest queued per source) and `fetch_details`
  (sites parallel, cooldown stops a site, requests/errors into source status); Phase `details` (+ en/lt/ru);
  `portal_sources` takes a shared robots checker; D42.
- 6.3 done: `jf-engine::progress` (Progress: phase, elapsed, 60-line ring, `scan_state.json` D43;
  read_scan_state); `get_scan_state` returns progress (ours or the other process's); UI shows elapsed time
  (+ en/lt/ru) and another process's phase/log. Errors/stats were already in place.
- 6.4 done: `jf-engine::rescore` (D44; NO_SCAN_YET + en/lt/ru), `stats.rescore_of`; SourceStatus deserialises.
  Command `rescore_start` comes with P8.
- 6.5 done: `jf-engine::report` (csv_report, html_report via askama `templates/report.html`, write_reports /
  write_run_reports, notification_text; D45); i18n `report.*` + `notifications.scan_done`; constants
  `REPORTS_DIR`, `LATEST_REPORT`; app writes reports after a scan.
- 6.6 done (`jf-engine` 26 tests): offline end-to-end scan with a detail page + reports, insta snapshots (stats,
  sources, CSV), run twice → identical; found the CSV listing only shown jobs → new store query
  `run_all_results`. **P6 done.**
- 7.2 done (`jf-platform` 13 tests + 1 ignored real launchd round trip, passed on this Mac): `scheduler`
  (DailyTime, Target, install/remove steps per OS, parsers, stable_exe, needs_repair/repair, installed; D46).
  Firing a headless scan needs the CLI (8.1).
- 7.3 done: `jf_platform::open` (checked_url, target_path, resolve → NOT_FOUND/BAD_TARGET/BAD_URL, ensure_config,
  open_command per OS; D47); app `open_target` uses it; errors NOT_FOUND / OPEN_FAILED (+ en/lt/ru).
- 7.4 done (`jf-platform` 20 tests): `reset` (D48), completeness test in jf-engine; NOT_CONFIRMED + confirm word
  (+ en/lt/ru). P7 code done; acceptance waits for P8.
- 8.1 done (`jobfinder` 14 tests): `cli` (parse, settings get/set, run_scan, run_settings), `runner` (shared
  scan + reports), `logging` (app/scan logs), `schedule::target`, startup with schedule self-repair; D49.
  Checked by hand: `--get`, unknown key, bad subcommand, `--help`, `scan --no-open` → NO_KEYWORDS + app.log.
- 8.2 done (`jobfinder` 32 tests): all plan commands registered (D50), ts bindings for their views; `runner::clients`
  shared by scans and portal tests; `item_of` for result rows.
- 8.3 done (`jobfinder` 37 tests): `actions`, `menu` (+ en/lt/ru), `window_state`, `start_scan` with notification,
  scheduled handoff/headless, tray; D51. Live-checked as listed under Acceptance.
- 9.1 done (UI 43 tests): api, store, toasts, Tabs, theme + contrast test, i18n `translate`/`errorMessage`,
  `tabs.*` + `app.close` (+ en/lt/ru); App.svelte on the store with six tabs (Results filled; others in 9.2–9.3).
- 9.2 done (UI 53 tests): `components/` Header, Stats (6 cards), Chart (SVG, tooltips, legend, table in
  `<details>`), ProgressPanel (spinner, phase, elapsed, log, close banner, other-process); `summary.ts` pure
  helpers; `header.*`, `stats.*`, `chart.*` (+ en/lt/ru). Checked in the real window (dark mode).
- 9.3 done (UI 71 tests, `jobfinder` 40): JobCard, Results/History/Scans/Sources/Profile/Settings tabs,
  QueryField, PortalsSection, ResetDialog; `jobs.ts`, `settings-form.ts`; Rust row/summary additions; D53.
  Checked in the real window: ⌘5 Settings (live preview), ⌘6 Profile.
- 9.4 done (UI 76 tests): mock backend + App.test.ts (load, keyboard tabs, scan→toast→Results, empty profile →
  CV upload/apply, language switch), i18n fallback test, export buttons; D54. P9 code done.
- 10.2 code done (UI 82 tests): `a11y.test.ts` (axe, skip link, dialog focus), focus/contrast test, `a11y.*`
  (+ en/lt/ru); D55. Real window: Tab shows the skip link with focus ring. VoiceOver pass left to the user.
  User test fix: uploaded-but-not-applied CV → Results says so (`app.cvState`), Profile shows a top "Apply" bar
  and an upload toast with the query count.
- 11.1 done (macOS): JobFinder.app 14.7 MiB, dmg 6.8 MiB (arm64); `codesign --verify` ok; Info.plist id/version/
  min OS checked; release app launched with real data (CLI `--get` works from the bundle). Fixes from that look:
  salary showed "€" twice; location repeated (`placeText`). Windows/Linux bundles moved to 12.1 (D28); D56.
- 11.2 done: release workflow + `scripts/release-check.sh` (checked locally: version/tag mismatch and >20 MB
  fail, sums, ditto zip keeps the signature); README Installing/Releasing; D57. Not run on GitHub yet (first
  tag at release). P11 done (macOS).
- Scoring check on the user's first real scan (1531 jobs, 615 shown): no saturation — score spread 0.5–1.0, only
  2 at 1.00, 20 ≥ 0.95. Role = 1 for 80 % and seniority = 1 for 92 % of shown jobs, so skills mostly decide
  the order. Per spec; revisit only if the user finds the list too broad (raise `min_score`/`min_fit`).
- 12.2 security part done on Mac (D58): least-privilege capability + guard tests, audits clean (deps
  upgraded); Rust 375 tests, UI 84. Rest of 12.2 (per-OS QA, rate-limit run, performance, 1.0.0 docs) open.
  Real window: data + events load with the narrowed capability. User request: only results scroll (D59),
  checked by scrolling the real window.
- 12.2 performance done (D60): schema v2 index + history rewrite, all queries < 200 ms at 50k/500; paged
  lists (+ sticky Full history filter); `/tmp/jf` DB migrated to v2 by the dev app. Rust 375 (+2 ignored),
  UI 86.
- User request (D61): Results = new job ads only; Full history grouped by scan, newest first. Rust 376, UI 89.
- User request (D62): UI scale slider 85–125 % in a top bar (window zoom); Edit menu translated. Rust 377, UI 91.
- User request (D63): favourites, applied/rejected status, archive of 90-day-old ads + clear, Apply button with
  the ad's apply link; tabs Favourites/Archive, 3 stats cards. Rust 387, UI 96; app boots on schema v3.
- User request (D64): skip ads older than `max_age_days` (30) before detail pages; posting dates per source.
- User request (D65): LinkedIn detail pages per scan 12 → 4 per source (fewer 429 waits).

## Open tasks

### M Thin Mac slice (D30) — after P3, before P4–P9 breadth
Acceptance (done 2026-12-08, user live scan): `cargo tauri dev` on macOS runs a real polite scan and lists ranked jobs. Later phases extend these
pieces instead of rebuilding them.

### P4 jf-sources (§3)
Acceptance (live smoke run by the user done 2026-12-08): every fixture parses (snapshots); §15 portal tests pass.

### P7 jf-platform (§9, §13)
Acceptance (open, needs P8: CLI scan + reset command): on macOS the schedule fires a headless scan and reset
removes it. Builder and reset tests pass.

### P8 src-tauri
Acceptance (macOS; checked: second launch focuses, ⌘Q quits + saves window.json, forwarded and headless
`--scheduled`; open for the user with queries set: scan from window/menu/tray; close blocked while scanning; second launch focuses; scheduled
run with GUI open shows progress.

### P9 ui (§11) — add en/lt/ru strings with each component
Acceptance (open for the user, live app): all of §11 reachable without menus; keyboard-only works; usable in all
three languages. Covered by App.test.ts on the mock; real-data look still pending (live smoke).

### P10 i18n + a11y (§11.6, §11.7)
- 10.1 Review LT/RU wording in context (user).
- 10.2 open: VoiceOver check by the user (code part done, see Status).

### P12 Cross-OS testing and release (D28)
- 12.1 On Windows and Linux (user's machines): bundles Windows `nsis`/`msi` (WebView2 bootstrapper, AUMID),
  Linux AppImage/deb (+rpm); build, run all gates, fix OS issues, verify close guard, tray,
  notifications, scheduler, reset.
- 12.2 QA scenarios per OS (install → CV → scan → results → schedule → reset → uninstall); rate-limit
  observation run; security re-check per OS (Mac part done, D58); performance re-check per OS (`perf.rs`, D60); README + CHANGELOG 1.0.0.

### P13 After v1
Updater (D9) · advanced settings (AHP matrix, weights, clamped rates, FX) · job notes · description
panel with highlights · "why hidden" view · region presets · settings import/export · OCR (D7) · offline
embeddings (D10).

## Risks
Sites change markup → fixtures, per-source status, zero-result warning. PDF text gaps → clear error, suggest
DOCX/TXT. Quit not blockable at OS shutdown → interrupted runs flagged. GUI + scheduled scan at once → lock +
handoff. Unsigned builds → instructions.
