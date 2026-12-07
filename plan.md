# JobFinder — Implementation Plan

A from-scratch, cross-platform (macOS / Windows / Linux) job scanner described in
[`CROSS_PLATFORM_SPEC.md`](CROSS_PLATFORM_SPEC.md) (cited as "spec §N"): **Rust** backend, **Tauri 2 + Svelte 5 +
TypeScript** frontend. Rules are in [`CLAUDE.md`](CLAUDE.md).

**How to work:** the task is the unit of work (D24). Implement one numbered task, run the gates, tick `[ ]` → `[x]`,
then take the next. A phase is complete when all its tasks are ticked **and** its acceptance criteria are met.
**All code is written from scratch from the spec (D27)** — no other project or folder is consulted. When a task is
finished, fold it into §3 "Status" as a one-line summary and delete its task text, so this file only lists open work.

---

## 1. Decision log

| # | Topic | Decision | Notes |
|---|---|---|---|
| D1 | Backend | Rust, Cargo workspace of focused crates | Pure logic separate from I/O for testability |
| D2 | Frontend partner | **Tauri 2 + Svelte 5 + TS + Vite** | Tauri gives in-process IPC (no localhost server), small bundles, and official plugins for tray, notifications, single-instance, dialogs and updater. Svelte 5 is light and has little boilerplate for a one-window, six-tab app. |
| D3 | Close / quit while scanning | **Blocked.** The window stays open and shows a "scan in progress" notice with live progress. No hide-to-tray. When idle, closing the window quits. | Resolves spec §1 [DECIDE] |
| D4 | Data import | **None.** The app starts with an empty data folder named `JobFinder` and never reads or imports data from anywhere else. | Resolves spec §2.1 [DECIDE]. The legacy Russian→key mapping (spec §11.6) is dropped. |
| D5 | GitHub | Own repo: https://github.com/TonyIvanoff/job_finder. | Updater (if enabled) points to the new repo |
| D6 | Binary `.doc` | **Rejected** with a clear, translated message ("Save as DOCX or PDF") | Resolves spec §7.1 [DECIDE] |
| D7 | OCR for scanned PDFs | **Backlog** (not v1) | Size and complexity cost |
| D8 | Code signing | v1 builds can ship **unsigned**, with first-launch instructions. CI has signing steps wired but switched off until certificates exist. | Resolves spec §1 [DECIDE] for v1 |
| D9 | Auto-update | **After v1** (Phase 13), using the Tauri updater against the new repo's Releases | Optional in spec |
| D10 | Semantic matching | **Backlog** | Must stay offline if ever added |
| D11 | IPC | Tauri commands (request/response) + Tauri events (scan progress push). The UI also polls state (1.5 s while scanning / 10 s idle, as in spec §11.3) as a safety net. | |
| D12 | Scheduled scan while GUI is open | The scheduled launch is forwarded to the running instance through single-instance, which starts the scan in the GUI with visible progress. If the GUI isn't running, the scan runs headless. | |
| D13 | Window state | Stored in our own `window.json` in the data folder, not in the window-state plugin, so reset covers it | |
| D14 | Query/skill parser | Implemented once, in Rust (`jf-core`). The UI calls a cheap command (debounced) for the live preview. | One source of truth |
| D15 | Chart | Hand-written SVG Svelte component (≤20 bars), no chart library | Fewer dependencies, CSP-friendly |
| D16 | Names | Product `JobFinder`, id `app.jobfinder.desktop`, env `JOBFINDER_HOME` (all placeholders, kept in one module) | See CLAUDE.md "Naming" |
| D17 | PDF library (S1) | **pdf-extract 0.12 + lopdf 0.39** (bumped from the 0.7/0.34 the plan assumed) | 0.7 fails on AESV2-encrypted PDFs ("encryption scheme not supported") — z-library-style downloads are encrypted; 0.12 extracts them (empty-password fallback). Diacritics/Cyrillic survive the whole corpus (Word & LinkedIn exports, 521-page Russian book). Quality good enough → no `pdfium-render` fallback. Caveat: adjacent text runs can concatenate ("IVANOVASIT") — the CV parser must tolerate missing spaces. |
| D18 | Close-guard mechanics (S2) | `on_window_event` + `WindowEvent::CloseRequested { api, .. }` + `api.prevent_close()` blocks every quit path; idle close → `Destroyed` → `ExitRequested` → exit. | Verified on macOS with tauri **2.11.6**: `setup` takes **1** arg, the `run` callback takes **2** (`&AppHandle, RunEvent`), `CloseRequested` is non-exhaustive. Phase 8 must target these signatures. |
| D19 | Headless notifications (S3) | Scheduled/CLI scans use **notify-rust** directly; the GUI keeps `tauri-plugin-notification`. | Works headless on macOS (plain + action-button variants). Windows AUMID and Linux D-Bus behaviour to be verified in Phases 11/12. |
| D20 | Tray fallback (S4) | Tray is **optional**; when the platform offers none, the app works without it. | `TrayIcon` + menu + click-to-show verified on macOS. Linux (from tauri docs): GNOME needs the AppIndicator extension, KDE native, XFCE needs the status-notifier plugin. |
| D21 | Webview data dir (S5) | Absolute path via `WebviewWindowBuilder::data_directory()`; reset = `clear_all_browsing_data()` now + deferred file deletion via a marker file on next start. | macOS WKWebView **ignores** `data_directory` (folder stays empty) → clear via API only there. Windows WebView2 locks its profile while running → deferred deletion. |
| D22 | Scheduled-scan handoff (S6) | Second launch forwards `args` + `cwd` into the running instance's single-instance callback, which focuses/unminimises the window. | Verified: `--scheduled --site=cv` arrives in the callback — the D12 mechanism works. |
| D23 | Spike workspace | `spikes/` is a separate virtual workspace pinned to `tauri = "=2.11.6"` (the app's version). | `tauri = "2"` resolves to 2.13.0, whose callback signatures differ (setup/run arity); keep spikes on the app's exact version. |
| D24 | Task granularity | Phases are split into small numbered tasks (e.g. `1.4.3`), each sized for one focused work session. Boxes are ticked per task; a phase ends when all its tasks are ticked and its acceptance criteria are met. | Requested 2026-12-06 so progress lands in small, reviewable pieces instead of whole phases. |
| D25 | CI/CD location | **Local only.** Per-task gates (fmt, clippy, test) run on the dev machine; the GitHub Actions matrix (`ci.yml`) stays but is triggered manually (`workflow_dispatch`) — pushes no longer run CI. | Requested 2026-12-07. Cross-OS acceptance criteria (Phases 2/7/11) can still be verified by dispatching the workflow when needed. |
| D26 | rustls crypto provider | reqwest 0.13 with `rustls-no-provider` (still `rustls-platform-verifier` = OS trust store) + rustls's **`ring`** provider, installed as the process default in `ReqwestFetcher::new`. | aws-lc-rs (reqwest's default) needs a C build (CMake/NASM on some Windows setups) and grows the bundle; `ring` builds everywhere. rustls 0.23.48 deprecates `ring` only for lacking post-quantum key exchange, irrelevant for scraping public job boards. Revisit when rustls 0.24 removes it. Decided 2026-12-07. |
| D27 | No reference implementation | **All code is written from scratch from the spec.** No other project, repository or folder (including any earlier app) is read, ported from or referred to. Where the spec points at old source files (`src/*.py`, `ui.html`, `window.js`) for data or strings, that pointer is void: we author the data, strings and fixtures ourselves from the spec text. | Requested 2026-12-07. Code written before this date stays; it is covered by our own tests. |

Open items to settle before the first public release (they don't block development):
- [ ] Final product name and bundle identifier
- [x] New GitHub repo URL — https://github.com/TonyIvanoff/job_finder (added 2026-12-06)
- [ ] Apple Developer ID / Windows code-signing certificate (yes / no / later)
- [ ] License for the new repo

---

## 2. Architecture overview

```
┌──────────────────────────── Tauri app process ────────────────────────────┐
│  ui/ (Svelte 5, webview)                                                  │
│     │ invoke(command)                ▲ events: scan://progress,            │
│     ▼                                │         scan://finished, ui://close-blocked
│  src-tauri  (commands, menus, tray, close guard, single-instance, CLI)    │
│     │                                                                     │
│     ├── jf-engine ──── jf-sources ──── jf-net (rate limiter, cooldown)    │
│     │      │               └── parsing (scraper, feed-rs, JSON-LD)        │
│     │      ├── jf-core (config, matching, salary, fit, AHP/TOPSIS)        │
│     │      └── jf-store (SQLite)                                          │
│     ├── jf-cv (text extraction + CV parser → profile patch)               │
│     └── jf-platform (data dir, scheduler, open, reset leftovers)          │
└───────────────────────────────────────────────────────────────────────────┘
 Same binary, CLI mode (no window):  jobfinder scan --no-open | --get k | --set k=v
 OS scheduler ──► jobfinder scan --scheduled ──► (GUI running?) forward to GUI : run headless
```

### 2.1 Process and concurrency model
- **One binary.** At startup, `main` parses the CLI (`clap`) **before** building the Tauri app:
  - `scan [--no-open] [--scheduled]`, `--get`, `--set` run as CLI commands.
  - With `--scheduled`: try the single-instance handshake first. If a GUI is running, forward the args and exit
    0. The GUI starts the scan, or skips it if one is already running.
  - With no args: GUI mode, registering the single-instance plugin. A second launch focuses the existing window.
- **Windows console:** the release binary uses the GUI subsystem. In CLI mode call `AttachConsole(ATTACH_PARENT_PROCESS)`
  so `--get`/`--set` output shows up in a terminal. The scheduler doesn't need a console.
- **Scan lock:** `scan.lock` in the data folder, an exclusive OS file lock (`fs4`). It is held for the whole scan
  by whichever process scans. Because it's an OS lock, it is released automatically if the process dies.
- **Scan state for other processes:** while scanning, the engine atomically writes `scan_state.json` (phase,
  started, elapsed, last 60 log lines). It writes at most once per second and deletes the file at the end. A
  GUI that finds the lock held by another process shows that progress read-only and disables Scan/Re-score/Reset.
- **Startup "interrupted" fix-up** (spec §2.3): mark `running` runs as `interrupted` **only if** the scan lock can
  be acquired. Otherwise another process is scanning right now.
- **Async:** `tokio` multi-thread runtime. One task per source (one worker per site). The per-host limiter
  serialises same-host requests. CPU-heavy parsing runs in `spawn_blocking`. SQLite access goes through one
  connection per process on a dedicated blocking thread (or `r2d2` with WAL).

### 2.2 Close / quit guard (D3)
- `WindowEvent::CloseRequested` on `main`: if a scan is running (in-process or the lock is held), call
  `api.prevent_close()` and emit `ui://close-blocked`. The UI shows a prominent banner/modal: "A scan is in
  progress. The app will be closable when it finishes," with phase, elapsed time and log. Otherwise allow the close
  and exit.
- Quit paths (custom app-menu Quit with Cmd/Ctrl+Q, tray Quit, `RunEvent::ExitRequested`) all go through one
  `request_quit()` with the same rule. Use a **custom** Quit menu item instead of the predefined one, so the guard
  can't be bypassed.
- OS shutdown/logout can't always be blocked. In that case the run stays `running` and is marked `interrupted`
  at the next start (spec §2.3). The results of a completed scan are written in one transaction at the end.
- After the scan ends, if a close was attempted during the scan, show a toast "Scan finished. You can close the
  window now." Don't auto-close.

### 2.3 Data folder (D4, D16)

| OS | Path |
|---|---|
| macOS | `~/Library/Application Support/JobFinder` |
| Windows | `%APPDATA%\JobFinder` |
| Linux | `$XDG_DATA_HOME/JobFinder` (default `~/.local/share/JobFinder`) |

`JOBFINDER_HOME` overrides the location. Contents follow spec §2.2, plus: `window.json`, `scan.lock`,
`scan_state.json` (transient), `logs/app.log`, `logs/scan.log`. All of these are covered by reset (Phase 7.4).

The webview data folder is set explicitly to `<data>/webview/` through the WebviewWindow `data_directory` option,
so it's inside our folder and covered by reset. **Spike S5** checks this works on all three OSes. If it doesn't,
the platform default location goes into the reset leftovers list.

### 2.4 IPC surface (Tauri commands)

All commands are restricted to the `main` window by Tauri capabilities. Request and response types derive
`serde` + `ts-rs`.

| Command | Purpose |
|---|---|
| `app_info` | version, OS, data dir, scanning flag, schedule status, last scan |
| `get_summary` | last 30 runs, totals, chart data (last 20 done), per-source status of last run |
| `get_scan_state` | phase, elapsed, log tail, error, `owner: self/other/none` |
| `get_results { run_id? }` | results of a run (default: latest done), new vs history split |
| `get_history` | all jobs ever shown with latest result, times matched, present in last scan |
| `get_settings` / `save_settings { patch }` | whitelisted keys only (spec §8). Validation errors carry codes. |
| `parse_queries { text, max }` | live preview: items, warnings (unclosed quote, over max) |
| `set_ui_lang { lang }` | saves immediately, rebuilds menus/tray |
| `cv_get` | parsed CV profile, applied flag/date, backup exists |
| `cv_upload_path { path }` | from the native dialog or drag-drop path |
| `cv_upload_bytes { name, b64 }` | fallback for HTML file input |
| `cv_apply { edits }` / `cv_restore` | apply the patch with backup / roll back |
| `scan_start` / `rescore_start` | refuse with `SCAN_RUNNING`, `NO_KEYWORDS`, `NO_COMPLETED_SCAN` |
| `schedule_get` / `schedule_set { enabled, hhmm }` | OS scheduler |
| `portals_list` / `portal_test { url, pattern }` / `portal_add {…}` / `portal_toggle {id}` / `portal_delete {id}` | custom sources (spec §3.2) |
| `open_target { kind: url\|data_folder\|latest_report\|config, url? }` | validated in Rust |
| `export_view { format, run_id, filter }` | optional CSV/JSON export (spec §10) |
| `reset_all { confirm_word }` | full reset + verification report |

Events: `scan://progress {phase, elapsed_s, line}`, `scan://finished {run_id, stats, error?}`,
`ui://close-blocked`, `ui://menu-action {action}` (menu/tray → UI: switch tab, focus portal URL, …).

---

---

## 3. Status (done work, one line per item)

**Phase 0 — skeleton and spikes: done.** Cargo workspace (`jf-core`, `jf-cv`, `jf-net`, `jf-sources`, `jf-store`,
`jf-engine`, `jf-platform`, `src-tauri` bin `jobfinder`), `ui/` (Vite + Svelte 5 + TS, svelte-check, vitest, eslint,
prettier), Tauri wired to `ui/`, `i18n/{en,lt,ru}.json` skeleton + loader, app constants module, icons, CI workflow
(`ci.yml`, manual dispatch — D25). Spikes S1–S6 recorded as D17–D23. `cargo tauri build` produces a working app.

**Phase 1 — `jf-core`: done** (126 tests, 99.5 % line coverage). Modules and their main API:
- `config` — typed `Config` with defaults (single source), `deep_merge` (REPLACE_WHOLE keys `skill_groups`,
  `title_red_flags`, `max_details_per_site`). `overrides` — `Overrides` store for `config.json` (overrides only),
  legacy-key mapping, `parse_set_value`. `settings` — `SETTINGS_KEYS` whitelist, `check_whitelist`,
  `validate_config`, `SettingsError::code()`.
- `text` — `norm`, `has_term` (job rule), `has_term_cv` (CV rule), `slug_words`, `pub(crate) compile` for constant
  regexes. `query` — `split_items`, `parse_queries` (+ `UNCLOSED_QUOTE` / `OVER_MAX`), `display`.
- `salary` — `parse_salary`, `api_number`, `from_api`, `to_monthly_gross` → `MonthlyGross`, `salary_filter`,
  `salary_score`, `SalaryDrop::key()`.
- `location` — `eu_eligibility`, `lt_location_score`. `job` — `JobText<'a>` (title, company, details,
  description, url), the scoring input.
- `fit` — `title_text`, `job_text`, `role_score`, `skill_score`, `LanguageRules`, `language_score`,
  `seniority_score`, `red_flags`, `FitFlag::text()`, `FitAnalyzer` (build **once per scan**), `analyze`,
  `quick_title_score`. Blank profile terms never match.
- `rank` — `ahp_weights` → `Ahp` (invalid matrix → `None`), `topsis_abs`. `evaluate` — `evaluate<T: Ord>(pool,
  cfg, seen, now, window_start)` → `Evaluation{jobs, shown, stats, ahp}`, `DropReason::text()`; the caller computes
  `window_start` (no clock in jf-core); invalid AHP matrix falls back to the default weights.

**Phase 2 — `jf-store`: tasks done** (21 tests). `Store::open` (WAL, busy_timeout 10 s, migrations on
`user_version`, `SchemaTooNew`), `close()`, `time::{to_iso, from_iso, now_iso}` (`%Y-%m-%dT%H:%M:%S` local);
schema v1 = spec §2.3 column for column; `upsert_jobs` (keeps cached description/salary/fetched_at; char limits
200/120/400/12 000); `create_run` / `finish_run` / `mark_interrupted` (call only while holding the scan lock);
`insert_results` (atomic, 4-decimal scores; `insert_results_on(&Connection)` for 6.6's single transaction);
`latest_done_run`, `get_run`, `run_results`, `summary`, `chart`, `history`, `known_jobs`, `cached_details`,
`run_jobs`. **Open:** cross-OS half of the acceptance — dispatch `ci.yml` once for Windows/Linux.

**Phase 3 — `jf-net`: in progress.** Done: `clock` (`Clock` trait, `SystemClock`, `FakeClock` on tokio time — tests
use `#[tokio::test(start_paused = true)]`); `fetch` (`Fetcher` trait, own `Response`/`FetchError`,
`ReqwestFetcher`: rustls + OS trust store + `ring` (D26), desktop UA, `Accept-Language`, 25 s / 15 s timeouts,
5 redirects, no cookies, 10 MB body cap, charset decoding).

---

## 4. Open work

### Phase 3 — `jf-net`: polite fetching (remaining)

- [ ] **3.3** Per-host limiter: host key with `www.` stripped; one in-flight request per host (async mutex);
      next-allowed instant = last + interval × (1 + rand·jitter); per-host intervals from config, default 4 s +
      fake-clock tests (interval + jitter bounds, serialisation per host and parallelism across hosts)
- [ ] **3.4** Retry policy for 429/503/999: `Retry-After` (seconds or HTTP-date via `httpdate`), else 30 s then
      90 s; max 2 retries; if still failing or Retry-After > 300 s → cooldown max(Retry-After, cooldown_hours) +
      tests (both Retry-After forms, back-off sequence)
- [ ] **3.5** `CooldownStore` persisted to `cooldown.json` (host → until, ISO), loaded at scan start, expired
      entries pruned. A cooled host is skipped for the rest of the scan with status `paused_until` + tests
      (write/load/expiry)
- [ ] **3.6** Progress hooks: emit log lines (`⏸ host: HTTP 429, waiting 30 s…`); polite floor: config values
      below the defaults are clamped up (log a warning) + test
- [ ] **3.7** `robots_allowed(url)` for `*` (`texting_robots` or a minimal parser). Missing robots.txt = allowed +
      tests
- [ ] **3.8** `check_portal_url(url)`: http/https only; reject `localhost`, `*.local`, private/loopback/link-local/
      unique-local IPv4 and IPv6. Resolve DNS and reject if **any** resolved address is private. Re-check on every
      custom-portal fetch, and pin redirects to public hosts + SSRF tests

No real sleeping in any test — the fake clock covers the timing behaviour.

**Acceptance:** the rate limiter test suite proves the defaults from spec §4 exactly, with no real sleeping in tests.

---

### Phase 4 — `jf-sources`: sources and parsing

**4.1 Common**
- [ ] **4.1.1** `Job` listing type (id `<site>:<num>`, site, url, title, company, details, geo, description?,
      salary?, date) + id rules: numeric key, else first 12 hex chars of MD5 of the key/URL (`md-5`) + test
- [ ] **4.1.2** `Source` trait: `region()`, `collect(ctx, keywords) -> stream of jobs + status`, optional
      `detail_url(job)`
- [ ] **4.1.3** URL canonicalisation (drop `#`/query), title fallback from slug words, keep the variant with the
      most text + test
- [ ] **4.1.4** Per-source status: found, requests, status (`ok` / paused message / robots), queued detail pages,
      last error (type + 120 chars)

**4.2 Built-in sources** (spec §3.1 URLs and link regexes) — each task ships its own hand-written fixture in
`fixtures/sources/<site>/` (listing + detail page modelled on the site's markup, fictional data) and a parser
snapshot test
- [ ] **4.2.1** `linkedin`, `linkedin_eu`: guest search API, step 10, `f_TPR=r604800`, `f_WT=2` for EU, keyword
      combining in groups of `linkedin_combine_keywords` with `"a" OR "b"`; card parsing (id from
      `/jobs/view/…(\d{6,})`, title, company, location, salary-info, `<time datetime>`), canonical URL
- [ ] **4.2.2** LT sources: `cvbankas` (`page`), `cvonline` (offset step 20, company from slug), `cvmarket`
      (step 25), `cvlt` (step 25)
- [ ] **4.2.3** Remote-EU sources: `jobicy` (per keyword), `himalayas` (per keyword, geo from
      `locationRestrictions` or "Worldwide (UTC±…)"), `remoteok` (once, USD/year), `wwr` (RSS per feed,
      "Company: Title" split)
- [ ] **4.2.4** Paging: `pages_per_keyword`; stop on empty page / nothing new / (setting) only already-known jobs
      + test

**4.3 Detail pages** (spec §3.4)
- [ ] **4.3.1** schema.org `JobPosting` JSON-LD (also in `@graph` and arrays): description, `baseSalary`
      (min/max/value, unitText YEAR/HOUR/MONTH) + fixture test
- [ ] **4.3.2** LinkedIn detail: description block + criteria items; salary from the compensation element or text
      + fixture test
- [ ] **4.3.3** Fallback: page text without nav/header/footer/aside/form/script/style; truncate to 12 000 chars
      + test

**4.4 Custom portals** (spec §3.2)
- [ ] **4.4.1** Portal model: id (lowercase alnum ≤12), name ≤40 (default = hostname), url (`{kw}` optional),
      pattern ≤80, region, enabled. Max 30 + validation test
- [ ] **4.4.2** `detect_job_links(page_url, html, pattern)`: the 6-step algorithm from spec §3.2 (same-site, nav
      word list EN+LT, group by first path segment, score = count + deep links + 8 for job-ish segments, ≥3 links)
      + spec §15 fixture test (`/jobs/`, first titles "IT Project Manager", "Service Desk Team Lead")
- [ ] **4.4.3** Feed detection + parsing (RSS/Atom via `feed-rs`); item description used as full description +
      RSS fixture test
- [ ] **4.4.4** `portal_test`: SSRF + robots → fetch with the first keyword or "manager" →
      `{found, kind, pattern, samples≤8}` or a failure reason (`ROBOTS_BLOCKED`, `NO_JOBS_FOUND`,
      `LOAD_ERROR{msg}`); `portal_add` allowed only after a successful test of the **same** URL (server-side
      token/cache of the last test result) + tests (nav filtering, pattern override)

**Acceptance:** every built-in source parses its fixture into the expected jobs (snapshot). The custom-portal tests
from spec §15 pass. A manual live smoke test (one keyword, one page per source, run by a developer only) is
recorded in the PR.

---

### Phase 5 — `jf-cv`: CV upload, extraction, parsing, profile patch

**5.1 Extraction** (spec §7.1)
- [ ] **5.1.1** Dispatch by extension + validation: extension allowlist, non-empty, ≤10 MB; extracted text
      ≥200 chars, else `SCANNED_OR_EMPTY`; `.doc` → error `DOC_UNSUPPORTED` (D6) + tests
- [ ] **5.1.2** PDF extraction (pdf-extract 0.12 + lopdf per D17, AESV2 empty-password fallback) + fixture test
- [ ] **5.1.3** DOCX (`word/document.xml`: paragraphs → `\n`, tabs) and ODT (`content.xml`: `text:p`/`text:h` →
      `\n`) + fixture tests
- [ ] **5.1.4** RTF stripper: control words, groups, `\'hh` escapes with code page, `\uN?` unicode, skip `\*`
      destinations, fonttbl/colortbl/stylesheet/info + fixture test
- [ ] **5.1.5** TXT/MD (UTF-8 with BOM handling, lossy fallback) + fixture test
- [ ] **5.1.6** Store as `cv/cv.<ext>` (delete the previous CV first; only the latest is kept) + test
- [ ] **5.1.7** Cross-format fixture: the same sample CV in PDF/DOCX/ODT/RTF/TXT (generated from one source
      text). Each extracts to text containing the key lines

**5.2 Parsing** (spec §7.2)
- [ ] **5.2.1** Author the constant data from spec §7.2: skill taxonomy (15 groups with term lists), 16 languages,
      11 cities with stems, role nouns (EN + LT), C-level map, group→query map, penalty pool, Nordic set + tests
- [ ] **5.2.2** Titles (≤12): capitalised phrases of ≤4 words ending in a role noun (EN + LT forms), lines
      ≤160 chars, + Chief … Officer / COO / CTO / CIO + test (spec §15 sample CV → "IT Project Manager")
- [ ] **5.2.3** Skills by the 15-group taxonomy, matched terms per group + test
- [ ] **5.2.4** Languages (16) + "basic level" detection within 30 chars + test (German basic — spec §15)
- [ ] **5.2.5** Years of experience from year ranges (month names, present/now/current/dabar/siol/nuo, Cyrillic
      "по наст.") + test
- [ ] **5.2.6** Seniority (lead title or ≥5 years), city (11 cities) + tests (senior, Vilnius — spec §15)
- [ ] **5.2.7** Search queries (≤7): title reduction to 2 meaningful words, C-level map, top-3 group queries
      (senior/non-senior variant), Nordic languages as queries + test (query "project manager" — spec §15)

**5.3 Profile patch** (spec §7.3) and apply/restore (spec §7.4)
- [ ] **5.3.1** `build_profile_patch(cv, base_profile)`: keywords, target_roles ≤20, skill_groups (full taxonomy
      terms), skill_groups_for_full = clamp(round(n·0.6), 2, 4), it_words ≤15, red-flag removal rules, seniority
      word sets, language bonus/penalty (Nordic mutual understanding), locations, exclude for senior + test (no
      junior roles in target_roles for the senior sample — spec §15)
- [ ] **5.3.2** `cv_profile.json`: parsed CV + patch + applied flag/date + file name/date + test
- [ ] **5.3.3** Apply with user edits (queries, ticked groups, skills; groups-for-full = clamp(round(n·0.6), 1, 4)):
      back up current overrides → `config.backup.json` (empty object if none), write the patch, mark applied + test
- [ ] **5.3.4** Restore: put the backup back, delete it, mark not applied + round-trip test

**Acceptance:** the spec §15 CV test passes. Extraction tests pass for every format on all three CI OSes with no
OS tools involved.

---

### Phase 6 — `jf-engine`: scan pipeline, rescore, reports

- [ ] **6.1** `ScanContext`: config snapshot, store, fetcher, clock, cooldowns, progress sink (channel),
      cancellation token (used only for app-level fatal errors; the user can't cancel a scan — spec §0)
- [ ] **6.2** Scan lock acquire/release (`scan.lock`, `fs4`). `SCAN_RUNNING` if it's held + test
- [ ] **6.3** Pipeline skeleton exactly per spec §5: pre-check `NO_KEYWORDS` → create run → load
      caches/known ids/cooldowns + test
- [ ] **6.4** Stage ① collect: task per source (selected regions + enabled sites + enabled custom portals);
      stop words on title+company+details+URL; reuse cached descriptions + fake-fetcher test
- [ ] **6.5** Stage ② details: by quick title score >0, caps `max_details` and `max_details_per_site`, the rest
      counted as "queued" + test
- [ ] **6.6** Stage ③ analyse + evaluate → upsert jobs + results + finish run (one transaction) + test
- [ ] **6.7** Progress: phase ①/②/③, elapsed, ring buffer of 60 log lines, emitted as events and mirrored to
      `scan_state.json` (≤1 write/s, atomic rename) + test
- [ ] **6.8** Per-source status + errors (type + first 120 chars). A failing source never stops the scan + test
- [ ] **6.9** Stats: raw, after_exclude, analyzed_full, cut_geo, cut_salary, cut_score, shown, new, recent + test
- [ ] **6.10** `rescore`: needs ≥1 completed run, refused while scanning, no network; take the last completed
      run's jobs, re-apply stop words + current config, save as a new run `regions="rescore"`,
      `stats.rescore_of` + test
- [ ] **6.11** CSV report (spec §10): BOM, columns in spec order, all collected jobs sorted by score + snapshot test
- [ ] **6.12** HTML report via askama (funnel, filter summary, regions, AHP weights + CR, fit formula, New
      table, collapsible History, per-source table, ≤15 unique errors; inline CSS, no JS needed or inline only,
      escaped), written to `reports/jobs_<YYYY-MM-DD_HHMM>.{csv,html}` + `reports/latest.html` + snapshot test
- [ ] **6.13** Notification text per language (spec §9) from i18n JSON + test
- [ ] **6.14** Integration test: full pipeline with a fake fetcher serving fixtures + fake clock → expected run
      row, results, stats, report files. Rescore test.

**Acceptance:** an offline end-to-end scan over fixtures produces deterministic stats and reports (snapshot). The
pipeline order and counters match spec §5.

---

### Phase 7 — `jf-platform`: OS integration

**7.1 Data dir**
- [ ] **7.1.1** `data_dir(os, env)` as a pure function with the `JOBFINDER_HOME` override + tests per OS (pure)
- [ ] **7.1.2** Runtime wrapper (`directories`/`dirs`); the folder is created on start + test

**7.2 Daily scheduler** (spec §9) — pure command/file builders, tested for all 3 OSes on any machine
- [ ] **7.2.1** Stable executable path: macOS `.app/Contents/MacOS/jobfinder`; Windows installed exe path; Linux
      `$APPIMAGE` if set (AppImage), else `current_exe()` + test
- [ ] **7.2.2** macOS: write `~/Library/LaunchAgents/app.jobfinder.daily.plist` (`StartCalendarInterval`
      Hour/Minute, ProgramArguments `[exe, scan, --scheduled, --no-open]`), `launchctl bootstrap gui/<uid>` /
      `bootout`, status = plist exists + parse time — builder + test
- [ ] **7.2.3** Windows: `schtasks /Create /SC DAILY /ST HH:MM /TN app.jobfinder.daily /TR "\"exe\" scan
      --scheduled --no-open" /F`, `/Query /TN … /XML` for status/time, `/Delete /F`. Run without a console
      window (`CREATE_NO_WINDOW`) — builder + test
- [ ] **7.2.4** Linux: `~/.config/systemd/user/jobfinder-daily.{service,timer}` (`OnCalendar=*-*-* HH:MM:00`,
      `Persistent=false`), `systemctl --user daemon-reload && enable --now`; fallback to a crontab line tagged
      `# jobfinder-daily` when `systemctl --user` isn't available — builder + test
- [ ] **7.2.5** Self-repair at startup: if a schedule exists but points to a different exe path, re-register it
      with the current path + test

**7.3 Open targets**
- [ ] **7.3.1** `open_target`: URL must be http/https (`url` crate); data folder / `reports/latest.html` /
      `config.json` via the opener plugin. A file target that doesn't exist yet returns `NOT_FOUND` (the UI
      explains: "no report yet" / "no settings saved yet"). Never create `config.json` just to open it + test

**7.4 Full reset** (spec §13)
- [ ] **7.4.1** Refuse while scanning (in-process or lock held by another process) + test
- [ ] **7.4.2** Reset order: remove the schedule → stop logging (drop the tracing appender guard) → close the DB
      connection → clear the webview (S5 result) → delete every child of the data folder → clear in-memory state
      (log ring, source status, seen set, cooldowns, cached config) → recreate the empty data folder → don't
      write `window.json` for the rest of this session + test
- [ ] **7.4.3** Verification report: remaining files (relative paths), schedule removed (re-query the OS),
      webview/cache leftovers, → `ok` / list. The UI shows "✅ All data deleted and verified" or "⚠ Deleted, but
      these remain: …". Confirm word per language (DELETE / IŠTRINTI / УДАЛИТЬ, final words in i18n), checked in
      Rust + test
- [ ] **7.4.4** Reset completeness test: create every known artifact in a temp data dir + fake scheduler → reset
      → nothing remains. **Add any new artifact to this test when you introduce it.**
- [ ] **7.4.5** After reset the app runs on the neutral default profile (empty overrides) + test

**Acceptance:** scheduler builders and reset tests pass on all OSes. A manual check on each OS that the
schedule is created, fires a headless scan and is removed by reset.

---

### Phase 8 — `src-tauri`: application shell

- [ ] **8.1** `main.rs`: CLI parse (`clap`): `scan [--no-open] [--scheduled]`, `--get <path>`, `--set
      <path=value>` (repeatable); Windows `AttachConsole` in CLI mode; otherwise GUI + test
- [ ] **8.2** Logging: `tracing` + rolling file appender `logs/app.log` (UTF-8, emoji-safe), scan log
      `logs/scan.log`, no CV content in logs + test
- [ ] **8.3** App state: `Arc<AppState>` (config cache, store handle, scan handle/status, log ring, reset flag) +
      startup sequence: ensure data dir → open store + migrate → interrupted fix-up (lock-aware) → schedule
      self-repair → restore window geometry from `window.json` (clamp to visible monitors) → show window
- [ ] **8.4** Commands: `app_info`, `get_summary`, `get_scan_state`, `get_settings` / `save_settings` (whitelist,
      validation errors carry codes)
- [ ] **8.5** Commands: `get_results`, `get_history`, `export_view`, `open_target`
- [ ] **8.6** Commands: `parse_queries`, `set_ui_lang` (saves immediately, rebuilds menus/tray)
- [ ] **8.7** Commands: `cv_get`, `cv_upload_path`, `cv_upload_bytes`, `cv_apply`, `cv_restore`
- [ ] **8.8** Commands: `scan_start`, `rescore_start` (refuse with `SCAN_RUNNING`, `NO_KEYWORDS`,
      `NO_COMPLETED_SCAN`) + the progress forwarder from the engine channel to `app.emit` (events from §2.4)
- [ ] **8.9** Commands: `schedule_get` / `schedule_set`, `portals_list` / `portal_test` / `portal_add` /
      `portal_toggle` / `portal_delete`
- [ ] **8.10** Every command maps errors to `{code, detail}`; capabilities file: `main` window only, a minimal
      plugin permission set (dialog open with CV filter, notification, opener restricted). CSP: `default-src
      'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src ipc:
      http://ipc.localhost`
- [ ] **8.11** **Close/quit guard** (§2.2) with a custom Quit item (D18 signatures)
- [ ] **8.12** **Single instance:** focus + unminimise on second launch. Forwarded `--scheduled` starts a scan
      if idle (D12/D22)
- [ ] **8.13** **Menus** (spec §11.5): App (About, Settings… ⌘/Ctrl+,, Hide ⌘H [macOS], Quit), Edit
      (predefined), Scan (Scan now S, Add job portal… P, Daily scan…), View (tabs 1–6, Refresh R, Reload
      Shift+R), Language (EN/LT/RU, checked), Files (open folder/report/config). macOS: system menu bar.
      Windows/Linux: window menu bar. Rebuilt on language change. Actions emit `ui://menu-action`.
- [ ] **8.14** **Tray** (spec §1): Show window · Scan now · Quit (guarded), localised, rebuilt on language
      change. Degrades gracefully when no tray is available (S4).
- [ ] **8.15** **Notifications** after every scan (GUI and CLI paths, S3 result). Optional: click opens app on
      Results.
- [ ] **8.16** Window geometry: save on move/resize (debounced) and on exit to `window.json`
- [ ] **8.17** CLI `scan` path: same engine, prints progress lines to stdout (if attached), writes reports,
      notifies, opens the report unless `--no-open`/`--scheduled`
- [ ] **8.18** Tests: CLI arg parsing, `--get/--set` round trip on a temp dir, command error mapping

**Acceptance:** from the window, menu and tray you can start a scan, close is blocked during the scan on all 3 OSes,
a second launch focuses the window, and a scheduled run with the GUI open shows its progress in the window.

---

### Phase 9 — `ui/`: Svelte 5 frontend

**9.1 Foundation**
- [ ] **9.1.1** `lib/api.ts`: typed wrappers over `invoke` using the `ts-rs` bindings + event subscriptions
- [ ] **9.1.2** Stores (runes): `app` (info, lang, scanning, owner), `summary`, `results`, `history`, `settings`,
      `cv`, `toasts`
- [ ] **9.1.3** Theme: CSS custom properties, light/dark via `prefers-color-scheme`, system font stack. Contrast
      checked (WCAG AA).
- [ ] **9.1.4** i18n: `t(key, params)` with en fallback, reactive language switch without reload. Error-code →
      message map.
- [ ] **9.1.5** Toasts (bottom right, 6 s, `aria-live="polite"`)
- [ ] **9.1.6** Keyboard shortcuts that mirror the menu (for Linux/Windows setups where the menu is hidden) and a
      tab bar with roving focus

**9.2 Shell layout** (spec §11.1–11.3)
- [ ] **9.2.1** Header: app name + subtitle, last scan / "No scans yet", EN/LT/RU buttons, primary 🔎 Scan
      (⏳ Scanning…, disabled while scanning anywhere)
- [ ] **9.2.2** Stats cards (6) + SVG bar chart (last 20 done scans: shown light, new dark overlaid, date
      labels, tooltip "date: matches N, new M", accessible table alternative), empty state
- [ ] **9.2.3** Scan progress panel: spinner, phase, elapsed (min s), live log (60 lines, auto-scroll). Events +
      polling 1.5 s/10 s. On finish: reload data, switch to Results, toast on error.
- [ ] **9.2.4** **Close-blocked banner/modal** (D3): shown on `ui://close-blocked`, embeds the progress panel,
      explains the window can be closed when the scan finishes. Toast on finish.
- [ ] **9.2.5** "Scan running in another process (scheduled)" state when `owner = other`

**9.3 Tabs** (spec §11.4)
- [ ] **9.3.1** **Results tab:** filter box (title/company/site/geo), "Scan <date> · sorted by best match", 🆕
      New and 🕘 History sections with counts + empty states, empty-profile state ("Your search profile is
      empty…" + button to Profile/CV)
- [ ] **9.3.2** **Job card** component: score (2 decimals) + bar + "fit 0.xx", title opens the URL via
      `open_target`, NEW badge, company · region flag · site · geo/details, first/last seen, components
      (role/skills/language/level), ✓ matched groups (tooltip with terms), ✗ missing, ⚠ flags (translated),
      ★ your skills, salary "lo–hi" (≈ if from net) "€/month gross"
- [ ] **9.3.3** **Full history:** every job ever shown, latest shown result, "matched in N scan(s)", present /
      not found in last scan, sorted by score
- [ ] **9.3.4** **Scans tab:** last 30 runs table (#, start, end, regions, collected, analysed, salary filtered,
      below threshold, matches, new, status ✅/⏳/⛔)
- [ ] **9.3.5** **Sources tab:** per-source status of the last run (★ for own portals), found, requests, status,
      queued, explanation of gentle mode. Last success date + warning after N consecutive zero-result scans
      (spec §16).
- [ ] **9.3.6** **Profile / CV — upload** (spec §7.4): drop zone (Tauri drag-drop event with the file path;
      HTML5 drop disabled on the window), "Choose file…" (dialog plugin, filter by allowed extensions), privacy note
- [ ] **9.3.7** **Profile / CV — parsed view:** file + date, applied status, title chips, editable queries field
      with live parser preview, skill-group checkboxes sorted by hits, "My skills & abilities" prefilled ≤30,
      languages with basic level, years, level, city, Apply / Restore, post-apply hint with Re-score / Scan buttons
- [ ] **9.3.8** **Settings — core** (spec §8): language, regions (≥1), queries + skills (live preview chips,
      warnings, notes), stop words, thresholds, salary min/target/max (target ≥ min), unknown salary show/hide,
      strict EU eligibility, sources checklist with LT/EU tags. After save: "✅ Saved — applies from the next
      scan" + "Re-score found jobs" button (if a scan exists).
- [ ] **9.3.9** **Settings — own portals:** form (name, URL, pattern, region); Test → result with samples
      (clickable), detected pattern auto-filled, Add only after a successful test of the same URL; list with ★,
      toggle, delete
- [ ] **9.3.10** **Settings — schedule, files, danger zone:** daily scan (checkbox + HH:MM + Apply + status
      text), files (open folder / report / config + data path), Danger zone (reset modal: list of what is
      deleted, "cannot be undone", type the localised word to enable "Delete permanently", show the verification
      result)
- [ ] **9.3.11** Menu actions: switch tab, focus portal URL field, open Daily scan section, refresh data, reload
      window

**9.4 UI tests**
- [ ] **9.4.1** A mock `invoke` layer so the UI runs in a plain browser (`npm run dev:mock`) for fast iteration
      and screenshots
- [ ] **9.4.2** vitest + @testing-library/svelte: job card rendering (escaping of hostile titles), chart, i18n
      fallback, settings validation messages, reset modal word gating, close-blocked banner

**Acceptance:** every feature of spec §11 is reachable from the window without menus. Keyboard-only navigation
works. Both themes pass contrast checks. The UI is fully usable in all three languages.

---

### Phase 10 — i18n completion and accessibility (spec §11.6, §11.7)

- [ ] **10.1** Write all UI, menu, tray and notification strings in en/lt/ru from spec §9 and §11 into
      `i18n/*.json`, with a consistent `area.key` scheme, platform-neutral copy and the product name from the
      constants module.
- [ ] **10.2** New strings for new features: close-blocked banner, other-process scan, `.doc` rejection, tray,
      error codes, reset verification, Sources warnings
- [ ] **10.3** CI check: all three files have identical key sets, no empty values, placeholders match
      (`{shown}`, `{n}`, …)
- [ ] **10.4** Accessibility pass: labels on all inputs, `aria-*` on tabs/modals/toasts, focus trap in modals,
      visible focus ring, reduced-motion support, screen-reader check (VoiceOver / NVDA / Orca smoke test)

**Acceptance:** the i18n key-parity check is green. The manual a11y checklist is done on one OS per screen reader.

---

### Phase 11 — Packaging, CI release pipeline

- [ ] **11.1** `tauri.conf.json` bundle targets: macOS `dmg` + `app` (universal or separate arm64/x64), Windows
      `nsis` (+ `msi`), Linux `appimage` + `deb` (+ `rpm` for Fedora)
- [ ] **11.2** Windows: WebView2 bootstrapper (`embedBootstrapper` or `downloadBootstrapper`), AppUserModelID set
      (for notifications), Start-menu shortcut
- [ ] **11.3** Linux: `.desktop` file, icons, declared deps (webkit2gtk-4.1, libayatana-appindicator)
- [ ] **11.4** Release workflow on tag `v*` (tauri-action): build all targets, attach to a draft GitHub Release
      in the **new** repo, generate checksums
- [ ] **11.5** Signing hooks present but disabled: macOS codesign + notarytool (secrets `APPLE_*`), Windows
      signtool/Azure Trusted Signing (secrets). Documented in `docs/RELEASING.md`.
- [ ] **11.6** Unsigned first-launch instructions in README (macOS: right-click → Open / `xattr -dr`; Windows
      SmartScreen "More info → Run anyway")
- [ ] **11.7** Bundle size budget: ≤ 20 MB installer per OS (to be checked once the PDF library is chosen)

**Acceptance:** tagging produces installable artifacts for all 5 platform/arch combos. Each installs, launches,
scans and uninstalls cleanly on a real/VM machine.

---

### Phase 12 — Hardening and release QA

- [ ] **12.1** Manual QA matrix: macOS 14/15 (arm64 + Intel), Windows 10 + 11, Ubuntu 22.04/24.04, Debian 12,
      Fedora 40+ (GNOME + KDE)
- [ ] **12.2** Scenarios per OS: fresh install → empty profile state → CV upload (each format) → apply → scan →
      results → close during scan is blocked → second launch focuses → daily scan fires (GUI closed and GUI open)
      → notification → reports open → custom portal test/add → rescore → language switch → dark mode → reset +
      verification → uninstall
- [ ] **12.3** Rate-limit observation run: log timestamps per host over a real scan. Confirm intervals ≥
      configured with jitter and no same-host overlap.
- [ ] **12.4** Security review: CSP, capabilities, `open_target` validation, SSRF (including DNS rebinding and
      redirects), `{@html}` grep, dependency audit (`cargo audit`, `cargo deny`, `npm audit`)
- [ ] **12.5** Performance: a DB with 50k jobs / 500 runs. History and summary queries < 200 ms. UI list
      virtualisation if needed.
- [ ] **12.6** README (features, install, privacy statement, screenshots with fictional data), CHANGELOG 1.0.0

**Acceptance:** the QA matrix is fully green, there are no open high-severity issues, and v1.0.0 is tagged.

---

### Phase 13 — After v1 (optional, in priority order)

- [ ] **13.1** Auto-update (Tauri updater, signed manifest, new repo Releases, opt-in check, privacy note) (D9)
- [ ] **13.2** Advanced settings page: AHP matrix editor with live CR, fit weights, rate limits clamped to
      polite minimums, FX rates (spec §8 [NEW])
- [ ] **13.3** Export current view CSV/JSON (spec §10 [NEW]), if not done in v1
- [ ] **13.4** Job states: applied / hidden / favourite + notes (new additive table)
- [ ] **13.5** Job detail side panel: cached description with highlighted matched terms
- [ ] **13.6** "Why hidden" view from `results.drop_reason`
- [ ] **13.7** Region presets beyond Lithuania
- [ ] **13.8** Import/export of settings and portals
- [ ] **13.9** OCR for scanned PDFs (D7)
- [ ] **13.10** Offline semantic matching with local embeddings (D10)

---

---

## 5. Order

```
Phase 0 ──► Phase 1 ┐
            Phase 2 ├─► Phase 4 ─► Phase 6 ─► Phase 8 ─► Phase 9 ─► Phase 10 ─► Phase 11 ─► Phase 12
            Phase 3 ┘   Phase 5 ─────────────┘  ▲
                        Phase 7 ────────────────┘
```


---

## 6. Risk register

| Risk | Impact | Mitigation |
|---|---|---|
| Portals change HTML / block bots | Sources silently return 0 | Fixture snapshot tests, per-source status, "last success" + consecutive-zero warning, conservative rate limits |
| Pure-Rust PDF extraction misses text on some CVs | Bad profile | Spike S1. pdfium fallback option. Clear error + suggest DOCX/TXT. |
| Close guard can't block every quit path on some OS | Lost scan | Spike S2. Results are saved in one transaction. Interrupted runs are flagged at next start. |
| Linux tray fragmentation | Tray missing on GNOME | Tray is optional. All actions live in the window and menu (spec §11.5 rule). |
| WebView2 files locked during reset | Reset verification fails | Spike S5: clear via API, defer deletion with a marker, verify on next start |
| Scheduled scan and GUI scan at the same time | Duplicate runs / DB contention | Cross-process lock + single-instance forwarding (D12) |
| Headless notifications need app identity | No notification from the schedule | Spike S3. Installer sets AUMID (Win). Bundle id (mac). |
| Unsigned builds scare users | Adoption friction | Clear instructions, signing hooks ready (D8) |
| `regex` crate has no look-behind | Wrong term matching | Explicit boundary checks + targeted tests (Phase 1.2) |

---

## 7. Traceability: spec → plan

| Spec § | Plan |
|---|---|
| 0 Principles | CLAUDE.md "Product invariants", Phases 3, 7.4, 8 |
| 1 Platform & shell | §2.1–2.2, Phases 0, 8, 11 |
| 2 Data storage | §2.3, Phases 1.1, 2 |
| 3 Sources | Phase 4 |
| 4 Polite fetching | Phase 3 |
| 5 Pipeline | Phase 6 |
| 6 Scoring | Phase 1.4–1.7 |
| 7 CV | Phase 5, Phase 9.3 Profile/CV |
| 8 Settings | Phase 1.1, 1.3, Phase 9.3 Settings |
| 9 Schedule & notifications | Phase 7.2, Phase 8 |
| 10 Reports | Phase 6, Phase 7.3 |
| 11 UI | Phases 8 (menus/tray), 9, 10 |
| 12 CLI | Phase 8 |
| 13 Reset | Phase 7.4 |
| 14 Security | CLAUDE.md "Security", Phases 3, 8, 12 |
| 15 Tests | Phases 1, 4, 5, 6, 7 acceptance criteria |
| 16 Limitations & ideas | Phase 9.3 Sources warnings, Phase 13 |
