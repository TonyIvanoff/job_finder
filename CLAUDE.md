# CLAUDE.md

Guidance for Claude Code when working in this repository.

## Project

**JobFinder** (working name; see "Naming" below) is a local, private, cross-platform desktop app (macOS, Windows,
Linux). It scans job portals in Lithuania and remote-EU job boards, matches every job against the user's uploaded
CV, and ranks the results with **AHP + TOPSIS**.

- **Source of truth for behaviour:** [`CROSS_PLATFORM_SPEC.md`](CROSS_PLATFORM_SPEC.md). Every rule, number,
  default, regex and edge case there must be matched unless this file or `plan.md` says otherwise.
- **Implementation plan and progress:** [`plan.md`](plan.md). Work **task by task** (numbered items like `1.4.3`,
  one focused work session each — see plan decision D24), not whole phases at once. Tick each checkbox as its
  task is completed; a phase is done when all its tasks are ticked and its acceptance criteria are met. Record any
  change to a decision in the plan's Decision log.
- This is a **from-scratch project**. The app does **not** import, read or migrate the data of the old
  LT_Job_Scanner app. It has **no connection** to the old GitHub repo, and it ships from its own new repo.

### Reference-only: the old implementation

The old Python app lives at `~/Desktop/claude_code.nosync/LT_Job_Scanner` (read-only for us). Use it **only** to
port constant data and test fixtures the spec points to:

| What | Where in the old repo |
|---|---|
| Skill taxonomy, languages, cities, role nouns, C-level map, group→query map, year-range regex | `src/cvparse.py` (`TAXONOMY`, `LANGS`, `PENALTY_POOL`, `NORDIC`, `CITIES`, `ROLE_NOUNS`, `CLEVEL`, `GROUP_QUERY`, `YEAR_RANGE`, …) |
| Default config | `src/jobscan.py` `DEFAULT_CONFIG`, `REPLACE_WHOLE` |
| Source URLs, link regexes, parsers | `src/jobscan.py` `SITES`, `API`, `api_*`, `parse_*`, `detect_job_links` |
| UI strings (EN/LT/RU, ~190 keys) | `src/ui.html` `I18N` |
| Menu strings | `src/window.js` `MT` |
| Notification text | `src/jobscan.py` `NOTIFY_TEXT` |
| Offline test fixtures | `tests/test_core.py` |

Never edit the old repo. Never add a runtime dependency on it, its data folder (`~/Library/Application
Support/LT_Job_Scanner`) or its GitHub repo. Port the logic into idiomatic Rust; don't transliterate Python
line by line. Old code comments are partly in Russian. All new code, comments and docs are in English.

## Tech stack

| Layer | Choice |
|---|---|
| Shell | **Tauri 2** (system webview: WKWebView / WebView2 / WebKitGTK) |
| Backend | **Rust** (stable, edition 2024), Cargo workspace, `tokio` async runtime |
| Frontend | **Svelte 5** (runes) + **TypeScript** + **Vite**, no SvelteKit, plain CSS with custom properties |
| DB | SQLite via `rusqlite` (`bundled` feature) |
| HTTP | `reqwest` + `rustls` + `rustls-platform-verifier` (OS trust store) |
| HTML / feeds | `scraper`, `feed-rs`, `serde_json` (JSON-LD, APIs) |
| CV text | `pdf-extract`/`lopdf` (PDF), `zip` + `quick-xml` (DOCX/ODT), own RTF stripper, plain UTF-8 (TXT/MD) |
| Reports | `csv` (UTF-8 BOM), `askama` templates (HTML) |
| Tauri plugins | single-instance, dialog, notification, opener, (updater later) |
| TS types from Rust | `ts-rs` (generated into `ui/src/lib/bindings/`) |
| Tests | `cargo test` (+ `insta` snapshots where useful), `vitest` for UI logic |

## Layout (target)

```
Cargo.toml                 workspace (single version number for the whole app)
crates/
  jf-core/                 pure logic: config model + deep-merge, text normalisation/matching, query parser,
                           salary parse/convert, fit analysis, location/eligibility, AHP, TOPSIS. No I/O.
  jf-cv/                   CV text extraction per format + rule-based CV parser + profile patch builder
  jf-net/                  HTTP client, polite rate limiter (Clock trait), cooldown store, robots.txt, SSRF guard
  jf-sources/              built-in sources (HTML/JSON/RSS), detail-page parsing, custom portals + link detection
  jf-store/                SQLite schema, migrations, repositories (jobs, runs, results)
  jf-engine/               scan pipeline, rescore, progress events, reports (CSV/HTML), notification text
  jf-platform/             data dir, OS scheduler (launchd / schtasks / systemd+cron), open path/URL, reset leftovers
src-tauri/                 app shell: commands, menus, tray, close guard, single-instance, CLI/headless entry
ui/                        Svelte 5 + TS frontend (tabs, components, i18n JSON)
i18n/                      en.json, lt.json, ru.json shared by UI, menus and notifications
fixtures/                  offline HTML/JSON/RSS/CV fixtures for tests
```

## Commands

Set `JOBFINDER_HOME` to a scratch folder **every time** you run the app or tests locally. Otherwise you read and
write the developer's real data folder. All commands below were verified in Phase 0. Keep this section in sync
when a command changes.

```bash
# backend (from repo root)
cargo fmt --all                                       # format
cargo clippy --workspace --all-targets -- -D warnings # lint (warnings are errors)
cargo test --workspace                                # all offline tests
cargo llvm-cov -p jf-core --summary-only              # coverage (needs cargo-llvm-cov + llvm-tools-preview)

# frontend (from ui/)
npm ci                                                # install deps (npm install also works)
npm run check                                         # svelte-check (types)
npm test                                              # vitest
npm run lint                                          # eslint
npm run format:check                                  # prettier check (npm run format writes)

# spikes (throwaway; own workspace, reuses the root target dir)
cd spikes && CARGO_TARGET_DIR=../target cargo build --workspace

# app
JOBFINDER_HOME=/tmp/jf cargo tauri dev                # dev window with isolated data
cargo tauri build                                     # installers for the current OS

# headless CLI — the entry point lands in Phase 8; hits real sites, slow
JOBFINDER_HOME=/tmp/jf cargo run -p jobfinder -- scan --no-open
JOBFINDER_HOME=/tmp/jf cargo run -p jobfinder -- --get salary.min
JOBFINDER_HOME=/tmp/jf cargo run -p jobfinder -- --set salary.min=3000
```

## Rules

### Product invariants (never break)
- **Local-first and private.** No account, no cloud, no telemetry, no analytics, no crash reporting. The only
  outbound traffic is requests to job sites (plus the update check, if enabled later). The CV never leaves the
  machine.
- **Polite crawling.** One request at a time per host, base pause + per-host pauses + up to 40 % jitter,
  back-off on 429/503/999 with `Retry-After`, max 2 retries, persistent multi-hour cooldown, `robots.txt` for
  custom portals. **Never** lower the defaults, remove jitter/back-off/cooldown, or allow parallel requests to one
  host. Any UI for rate settings must clamp to values that are at least as polite as the defaults.
- **One scan at a time, across processes.** A cross-process lock file in the data folder guards scans (GUI and
  headless/scheduled).
- **A running scan always finishes and saves.** While a scan runs, closing the window or quitting (window close
  button, Cmd/Ctrl+Q, menu, tray) is **blocked**. The window stays open and shows a "scan in progress" notice with
  live progress. No hiding to tray. When no scan is running, closing the window quits the app.
- **Full reset is complete and verified.** Anything new the app writes (files, scheduled tasks, webview data,
  window state, logs, scan-state files) must be added to `reset` **and** to its verification.

### Security
- No local HTTP server. UI ↔ core only via Tauri commands/events. Tauri capabilities allow commands for the
  `main` window only. No remote content is loaded in the webview. Strict CSP (no `unsafe-eval`, no remote
  scripts).
- Everything that comes from job sites is untrusted. Svelte escapes text by default, so **never** use `{@html}`
  with site data. HTML reports escape all fields (askama auto-escape on).
- Opening things: only `http`/`https` URLs, or the fixed data-folder targets (folder, latest report, config).
  Validate this in Rust, not in the UI.
- Custom portal URLs: SSRF guard (http/https only; reject `localhost`, `*.local`, private/loopback/link-local
  IPs, **after DNS resolution too**) + `robots.txt` check.
- Uploads ≤ 10 MB. Never log CV contents.

### Code
- Keep `jf-core` and the parsing parts of `jf-cv`/`jf-sources` **pure** (no I/O, no clock, no globals) so they
  are unit-testable on any OS. Time comes in through a `Clock` trait. HTTP goes through a `Fetcher` trait.
- All OS-specific behaviour lives in `jf-platform` behind functions that take an explicit `Os` parameter for
  command building, so the macOS/Windows/Linux variants are testable on any machine. Don't scatter `cfg!`
  checks elsewhere.
- Paths: always `std::path`/`PathBuf` from the data-dir helper. Never hard-code separators or OS folders.
- All text files are read and written as UTF-8 (`config.json` pretty-printed). CSV gets a UTF-8 BOM.
- The `regex` crate has no look-behind. Implement word-boundary rules from spec §6.1 (start-of-word match,
  ≤3-char whole-word, CV "not preceded by letter/`+`/`#`/`.`") with explicit character checks, and test them.
- Errors: `thiserror` in library crates, `anyhow` only in `src-tauri`. Errors sent to the UI carry a stable code
  (`NO_KEYWORDS`, `BAD_URL`, `SCAN_RUNNING`, …) plus details. The UI translates the code.
- No `unwrap()`/`expect()` on data from the network, files or the user.
- DB schema changes are **additive only** (new tables/columns with defaults). Schema version in `PRAGMA user_version`.
- Config: defaults live in one Rust module. `config.json` stores **only user overrides** and is written only when
  the user saves something. Deep-merge over defaults. `skill_groups`, `title_red_flags`, `max_details_per_site`
  replace instead of merge. Settings editable from the UI go through one whitelist.

### i18n
- Every user-visible string goes into **all three** of `i18n/en.json`, `lt.json`, `ru.json` (UI, menus, tray,
  notifications, reset dialog, error codes). English is the default and fallback.
- Stored values (skill group names, flags, pause statuses) are English keys and are translated at display time.
- Strings must be platform-neutral (no "Mac", "Notification Center", "LaunchAgent" in UI text).

### Tests
- Tests are offline. Fixtures live in `fixtures/`. Spec §15 tests must all exist and pass. Add tests for every
  new pure function.
- Rate limiter, cooldown and scheduler logic are tested with a fake clock / pure command builders.

### Process
- Before writing code for a phase, re-read the relevant spec sections.
- Bump the workspace version and add a `CHANGELOG.md` entry for user-visible changes.
- Commit only when asked. Branch first if on `main`.

## Naming

Working name **JobFinder**. Changing it means editing one constants module plus packaging metadata:

| Item | Value |
|---|---|
| Product name | `JobFinder` |
| Bundle identifier | `app.jobfinder.desktop` (placeholder, final before first release) |
| Data folder name | `JobFinder` (deliberately **not** `LT_Job_Scanner`, so we never touch the old app's data) |
| Data-dir override env var | `JOBFINDER_HOME` |
| Scheduler task name | `app.jobfinder.daily` (LaunchAgent label / Task Scheduler name / systemd unit `jobfinder-daily`) |
