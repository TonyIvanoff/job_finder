# JobFinder — Implementation Plan

A from-scratch, cross-platform (macOS / Windows / Linux) rewrite of the job scanner described in
[`CROSS_PLATFORM_SPEC.md`](CROSS_PLATFORM_SPEC.md) (cited below as "spec §N"). It uses a **Rust** backend and a
**Tauri 2 + Svelte 5 + TypeScript** frontend.

Rules for working on this plan are in [`CLAUDE.md`](CLAUDE.md). **The task is the unit of work**: every numbered
item (e.g. `1.4.3`) is one small deliverable — implement it, run its tests, tick `[ ]` → `[x]`, then take the next
one. Tasks are sized for one focused work session (typically well under ~200 lines including tests). A phase is
complete when all its tasks are ticked **and** its **acceptance criteria** are met. Don't start a phase until the
previous phase's criteria are met (phases marked "parallel" are the exception).

---

## 1. Decision log

| # | Topic | Decision | Notes |
|---|---|---|---|
| D1 | Backend | Rust, Cargo workspace of focused crates | Pure logic separate from I/O for testability |
| D2 | Frontend partner | **Tauri 2 + Svelte 5 + TS + Vite** | Tauri gives in-process IPC (no localhost server), small bundles, and official plugins for tray, notifications, single-instance, dialogs and updater. Svelte 5 is light and has little boilerplate for a one-window, six-tab app. |
| D3 | Close / quit while scanning | **Blocked.** The window stays open and shows a "scan in progress" notice with live progress. No hide-to-tray. When idle, closing the window quits. | Resolves spec §1 [DECIDE] |
| D4 | Old-app data | **Not imported, not read.** New data folder name `JobFinder` (not `LT_Job_Scanner`), so the old app's folder is never touched. | Resolves spec §2.1 [DECIDE]. Legacy Russian→key mapping (spec §11.6) is **dropped**, since no old data exists. |
| D5 | GitHub | New, separate repo: https://github.com/TonyIvanoff/job_finder. No link to the old repo. | Updater (if enabled) points to the new repo |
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

| Command | Purpose | Replaces old API |
|---|---|---|
| `app_info` | version, OS, data dir, scanning flag, schedule status, last scan | – |
| `get_summary` | last 30 runs, totals, chart data (last 20 done), per-source status of last run | `/api/summary` |
| `get_scan_state` | phase, elapsed, log tail, error, `owner: self/other/none` | `/api/state` |
| `get_results { run_id? }` | results of a run (default: latest done), new vs history split | `/api/results` |
| `get_history` | all jobs ever shown with latest result, times matched, present in last scan | `/api/history` |
| `get_settings` / `save_settings { patch }` | whitelisted keys only (spec §8). Validation errors carry codes. | `/api/settings` |
| `parse_queries { text, max }` | live preview: items, warnings (unclosed quote, over max) | – |
| `set_ui_lang { lang }` | saves immediately, rebuilds menus/tray | – |
| `cv_get` | parsed CV profile, applied flag/date, backup exists | `/api/cv` |
| `cv_upload_path { path }` | from the native dialog or drag-drop path | `/api/cv/choose` |
| `cv_upload_bytes { name, b64 }` | fallback for HTML file input | `/api/cv/upload` |
| `cv_apply { edits }` / `cv_restore` | apply the patch with backup / roll back | `/api/cv/apply`, `/restore` |
| `scan_start` / `rescore_start` | refuse with `SCAN_RUNNING`, `NO_KEYWORDS`, `NO_COMPLETED_SCAN` | `/api/scan`, `/api/rescore` |
| `schedule_get` / `schedule_set { enabled, hhmm }` | OS scheduler | `/api/schedule` |
| `portals_list` / `portal_test { url, pattern }` / `portal_add {…}` / `portal_toggle {id}` / `portal_delete {id}` | custom sources (spec §3.2) | `/api/portals*` |
| `open_target { kind: url\|data_folder\|latest_report\|config, url? }` | validated in Rust | `/api/open` |
| `export_view { format, run_id, filter }` | optional CSV/JSON export (spec §10) | – |
| `reset_all { confirm_word }` | full reset + verification report | `/api/reset` |

Events: `scan://progress {phase, elapsed_s, line}`, `scan://finished {run_id, stats, error?}`,
`ui://close-blocked`, `ui://menu-action {action}` (menu/tray → UI: switch tab, focus portal URL, …).

---

## 3. Phases

### Phase 0 — Repository, tooling, spikes

**0.1 Skeleton**
- [x] `git init`, `.gitignore` (target/, node_modules/, ui/dist/, *.log), `README.md` stub, `CHANGELOG.md`,
      `LICENSE` (once chosen — still open, see Decision log open items)
- [x] Cargo workspace with empty crates: `jf-core`, `jf-cv`, `jf-net`, `jf-sources`, `jf-store`, `jf-engine`,
      `jf-platform`, plus `src-tauri` (bin `jobfinder`). Single `version` in `[workspace.package]`. Omit `version`
      in `tauri.conf.json` so Tauri uses the Cargo version.
- [x] `rust-toolchain.toml` (stable), `rustfmt.toml`, workspace clippy lints (`unwrap_used = "deny"` in lib crates)
- [x] `ui/`: Vite + Svelte 5 + TS, `svelte-check`, `vitest`, `eslint` + `prettier`
- [x] `cargo tauri init` wired to `ui/` (devUrl / frontendDist). Window 1240×860, min 820×560.
- [x] `i18n/{en,lt,ru}.json` (empty structure) + a loader shared by Rust (`include_str!`) and the UI (Vite import)
- [x] App constants module (name, identifier, data-folder name, env var, scheduler ids), per D16
- [x] Icon set generated from one SVG/PNG source (`cargo tauri icon`): `.icns`, `.ico`, PNGs
- [x] CI: GitHub Actions matrix `macos-14` (arm64), `macos-13` (x64), `windows-latest`, `ubuntu-22.04`, running
      fmt, clippy, `cargo test`, `npm run check`, `npm test`. Linux job installs `libwebkit2gtk-4.1-dev`,
      `libayatana-appindicator3-dev`, `librsvg2-dev`. (Workflow file in place; first run happens on first push —
      the repo has no commits yet.)
- [x] Update the Commands section of `CLAUDE.md` with the final commands

**0.2 Spikes** (timeboxed, throwaway code in `spikes/`, findings recorded in the Decision log)
- [x] **S1 PDF text quality:** run `pdf-extract` (+ `lopdf` direct) over 5–10 real-world CV PDFs (Word export, Google
      Docs, LaTeX, Canva). If quality is poor, evaluate `pdfium-render` with a bundled pdfium (size cost).
      → **Done:** pdf-extract **0.12** + lopdf **0.39** (0.7 failed on AESV2-encrypted PDFs); quality good on the
      corpus (Word & LinkedIn CV exports, 521-page Cyrillic book, encrypted z-library book) → no pdfium fallback
      needed. Caveat recorded for the CV parser (D17).
- [x] **S2 Close guard:** confirm `prevent_close` + custom Quit + `ExitRequested` can block every quit path on all
      3 OSes, including macOS Dock "Quit" and Windows taskbar "Close window".
      → **Done (macOS):** `prevent_close` blocks `window.close()` while scanning; idle close → `Destroyed` →
      `ExitRequested` → exit (D18). Windows/Linux quit paths to re-verify in Phases 8/11.
- [x] **S3 Notifications from CLI mode:** confirm the notification plugin (or `notify-rust`) works from a headless
      run on macOS (needs the bundle identity), Windows (AppUserModelID from the installer) and Linux (D-Bus).
      → **Done:** notify-rust works headless on macOS (plain + action button) (D19). Windows/Linux verified in
      Phases 11/12.
- [x] **S4 Linux tray:** check behaviour on GNOME (needs the AppIndicator extension), KDE and XFCE. Define the
      fallback when no tray is available (the app works without one).
      → **Done:** tray built and works on macOS; Linux DE behaviour documented (GNOME AppIndicator ext / KDE native
      / XFCE status-notifier); fallback defined — tray is optional (D20).
- [x] **S5 Webview data dir:** set `data_directory` per platform. Confirm it can be cleared or deleted during
      reset while the app runs (WebView2 locks files). If not: clear via `clear_all_browsing_data()` + delete on
      next start with a marker file, and verify then.
      → **Done:** macOS WKWebView ignores `data_directory` (folder stays empty) → reset uses
      `clear_all_browsing_data()` on macOS; Windows keeps the deferred marker-file deletion (D21).
- [x] **S6 Single-instance + args forwarding** of `--scheduled` from a second process into the running GUI.
      → **Done:** second launch forwarded `--scheduled --site=cv` + cwd into the running instance (validates D12).

**Acceptance:** `cargo tauri dev` opens an empty window on all three OSes (checked in CI build jobs + local
macOS). CI is green. Each spike has a recorded outcome.
→ **Met locally:** `cargo tauri build` produced a working `JobFinder.app` + DMG; all gates green (fmt, clippy
`-D warnings`, `cargo test --workspace`, `npm run check`, `npm test`, eslint, prettier); every spike has a
recorded outcome (D17–D23). The CI matrix runs on first push (repo has no commits yet).
→ **CI fix (2026-12-07):** the first push ran red for three reasons: the `build` job never ran `npm ci`
(so `npm run build` → exit 127); `cargo tauri` existed only on the ubuntu job (`no such command: tauri`
on macOS/Windows); and both macOS labels were retired (`macos-14` Nov 2026, `macos-13` Dec 2025). Fixed in
`.github/workflows/ci.yml`: `npm ci` added to the `build` job; it installs the prebuilt `@tauri-apps/cli`
via npm on every OS and runs `tauri build`; labels `macos-14`→`macos-15`, `macos-13`→`macos-26-intel`.
Verified: run 47776605977 — all 8 jobs green, incl. the ubuntu AppImage/DEB bundling.

---

### Phase 1 — `jf-core`: pure domain logic (parallel with Phase 2/3)

**1.1 Config model** (spec §8, old `DEFAULT_CONFIG`)
- [x] **1.1.1** Typed `Config` struct (serde) with every key and default from spec §3.1, §4, §6, §8 and the old
      `DEFAULT_CONFIG`: keywords, exclude, locations, sites, ui_lang, regions, custom_sources, linkedin_*, wwr_feeds,
      strict_eu_eligibility, fx_to_eur, pages_per_keyword, max_details, max_details_per_site, new_window_hours, rate.*,
      linkedin_combine_keywords, stop_paging_when_no_new, min_score, min_fit, salary.*, criteria, ahp_matrix,
      profile.* (target_roles, role_words, it_words, skill_groups, skill_groups_for_full, custom_skills,
      custom_skills_for_full, language_bonus, language_penalty, seniority_good/low, title_red_flags, fit_weights,
      red_flag_penalty) + serde round-trip test
      → **Done:** `crates/jf-core/src/config.rs` — typed `Config` + nested structs, closed sets as serde enums
      (`Site`/`Region`/`UiLang`/`Criterion`, lowercase keys), open dictionaries as `BTreeMap` (deterministic JSON);
      `Default` impls are the single source of truth for every default; legacy `delay_seconds`/`min_salary` accepted.
      7 offline tests pass (round-trip, spec-table spot-checks, enum key strings, legacy keys, unknown keys,
      partial-override fill).
- [x] **1.1.2** `deep_merge(defaults: Value, overrides: Value)` with the REPLACE_WHOLE keys `skill_groups`,
      `title_red_flags`, `max_details_per_site` + tests
      → **Done:** `crates/jf-core/src/config.rs` — `pub fn deep_merge(&Value, &Value) -> Value` mirroring the old
      app's semantics: objects merge recursively except the `REPLACE_WHOLE` keys (checked at **every** depth, so
      nested `profile.skill_groups`/`title_red_flags` are replaced too); arrays/scalars/type mismatches/unknown keys
      take the override; defaults-only keys survive; `null` overrides = none; inputs unmutated. 5 offline tests pass
      (nested merge, replace-whole at depth, arrays/scalars/mismatches, null/empty/non-object edges, and the
      merge-over-`to_value(Config::default())` → typed-`Config` pipeline). `serde_json` promoted to a jf-core
      dependency.
- [x] **1.1.3** Overrides store: load `config.json` (missing = no overrides), `set(path, value)`, `get(path)`, and
      write only on save, pretty UTF-8 + tests
      → **Done:** `crates/jf-core/src/overrides.rs` — `Overrides` store: `load` (missing/empty file = no
      overrides), `from_value`, `save` (pretty 2-space UTF-8 JSON, **overrides only** — the old app wrote the
      merged config), `get`/`set` on dotted paths (old `setdefault` walk; non-object intermediates replaced;
      numeric segments index arrays), `merged()` (defaults + overrides via `deep_merge`) and `config()` (typed
      `Config`, schema violations → `Invalid`). Errors: `OverridesError` via thiserror. The store is the one
      jf-core module doing `std::fs` against an explicit path (no globals/clock/I/O crates). 8 offline tests
      (tempfile dev-dep) pass; jf-core now has 20.
- [x] **1.1.4** Settings whitelist + validation per spec §8: ui_lang ∈ {en,lt,ru}; regions non-empty ⊆ {lt,eu};
      keywords ≤25 × ≤60 chars; custom_skills ≤60; thresholds 0–1; salary target ≥ min; etc. + tests with error codes
      → **Done:** `crates/jf-core/src/settings.rs` — `SETTINGS_KEYS` (exactly the 15 keys of the §8 table; the
      "Daily scan" row is the OS scheduler, not a config key; `new_window_hours` is in the table so it is
      whitelisted even though the form omits it; everything in the "Advanced (config file only)" paragraph is
      excluded) + `check_whitelist(patch)` walking leaf dotted paths (nested objects recursed, list items are
      values, an empty object at a non-leaf path fails on that path; first error deterministic — sorted key
      order) + `validate_config(&Config)`: regions non-empty; keywords ≤25 × ≤60 chars; custom_skills ≤60;
      min_score/min_fit ∈ [0,1]; salary fields ≥0 with target ≥ min; portals ≤30 with id 1–12 lowercase
      alphanumerics, name ≤40, pattern ≤80 — lengths counted in **characters**, not bytes. Closed sets
      (`ui_lang`/`regions`/`sites` enums) are enforced by deserialization and not re-checked; `new_window_hours`
      is a `u32`, so its bound holds by construction. `SettingsError` (thiserror) with stable `code()`s:
      NOT_WHITELISTED, NO_REGIONS, TOO_MANY, TOO_LONG, OUT_OF_RANGE, SALARY_TARGET_BELOW_MIN, BAD_SOURCE_ID.
      11 offline tests pass; jf-core now has 31. Gotcha: clippy's `field_reassign_with_default` fires on the
      first direct field assignment after `let mut cfg = Config::default()` — tests use struct-update syntax
      (`Config { field: …, ..Default::default() }`) instead.
- [x] **1.1.5** Legacy `delay_seconds` accepted but unused (or mapped to `rate.interval_seconds` if larger) + test
      → **Done:** `map_legacy_keys` in `crates/jf-core/src/overrides.rs`, applied inside `Overrides::merged()`
      so `config()`, validation and the future `--get` all see the effective values (one load path, like the old
      app's `load_config`). `min_salary` → `salary.min` only when the raw overrides hold **no** `salary` key —
      a partial or `null` `salary` override counts as present, mirroring the old `"salary" not in user` (the old
      truthiness check is unobservable: `0` maps onto the default floor anyway). `delay_seconds` →
      `rate.interval_seconds` only when **larger** than the effective (post-merge) rate: the politeness
      invariant never lets a setting lower the pause, so the legacy value can only raise it; a user override of
      `rate.interval_seconds` participates in the comparison. Both keys stay readable on the typed `Config` and
      are never rewritten by `save` (overrides only). 2 offline tests pass; jf-core now has 33. Gotcha:
      `Value::from(f64)` is f64-backed (`2000.0`) and `PartialEq`-differs from `json!(2000)`'s integer form —
      assert mapped numbers by parsing through `json!(from_str::<Value>(…))`.
- [x] **1.1.6** CLI value parsing for `--set`: JSON first, else string + test
      → **Done:** `parse_set_value(raw) -> Value` in `crates/jf-core/src/overrides.rs` — `serde_json::from_str`,
      falling back to `Value::String(raw)` on any parse error (the old `cfg_set`: `json.loads(raw)` except
      `ValueError` → raw; spec §12). Decisions: strict JSON, so `NaN`/`Infinity` (which Python's `json`
      accepted) become strings; a quoted JSON string loses its quotes (`"\"x\""` → `x`); surrounding whitespace
      is fine for both parsers; `"null"` → `Value::Null` stored as-is — the old deep-merge's `None` replaced
      too, so there is no reset-to-default semantics and the typed config surfaces a null leaf as
      `Invalid`. The `path=value` split on the first `=` stays with the clap CLI (8.1). 2 offline tests pass;
      jf-core now has 35. Sub-phase **1.1 complete** (1.1.1–1.1.6).

**1.2 Text normalisation and matching** (spec §6.1)
- [x] **1.2.1** `norm()`: NFKD, strip combining marks, lowercase (`unicode-normalization`) + tests (`vadovė`↔`vadov`,
      Cyrillic)
      → **Done:** `pub fn norm(&str) -> String` in the new `crates/jf-core/src/text.rs` (registered in
      lib.rs; `unicode-normalization = "0.1"` added to jf-core deps). Exact mirror of the old app's `norm`:
      `text.chars().nfkd()` → drop chars with non-zero canonical combining class → `to_lowercase()`, in
      that order. Fidelity win: the crate's `char::canonical_combining_class` is the same UCD table
      Python's `unicodedata.combining` reads, so no general-category approximation was needed. Gotchas:
      `UnicodeNormalization` is a trait on `char` iterators (`text.chars().nfkd()`), not an enum with
      `.normalize()`; `str::starts_with` takes `&String`/`&str`, not `String`. 3 offline tests (LT
      diacritics + the `vadovė`↔`vadov` prefix relation + decomposed-input equivalence + idempotence;
      Cyrillic ё/й decompose while Ukrainian і survives; non-marks survive, empty input, `İ` edge).
      jf-core now has 38.
- [x] **1.2.2** `has_term(term, text)`: match at word start. Terms ≤3 chars must match a whole word + tests
      (`sla`≠`slack`)
      → **Done:** `pub fn has_term(&str, &str) -> bool` + private `is_word_char` in
      `crates/jf-core/src/text.rs`. Explicit char checks, no regex (CLAUDE.md: the `regex` crate has no
      look-behind; the same infrastructure serves 1.2.3). Both sides normalised with `norm()` **inside**
      the function — the old app normalised at call sites (`has(norm(t), text)`, jobscan.py `has`);
      `norm` is idempotent, so hot loops may pre-normalise the text once and still pass it in.
      Word-start = position 0 or a non-word char before; whole-word (≤3 **chars**, `chars().count()`) =
      end of text or a non-word char after; word char = alphanumeric or `_` (the practical LT/EN/RU
      subset of Python/regex `\w`). Empty term matches only when the text has a word character (the old
      `\b`+`\b` pattern quirk). 4 tests (word-start incl. multi-word/hyphenated terms, `sla`≠`slack`
      with punctuation/digit neighbours, LT/Cyrillic normalisation on both sides, empty term).
      jf-core now has 42.
- [x] **1.2.3** `has_term_cv(term, text)`: also not preceded by a letter, `+`, `#` or `.` (no look-behind; explicit
      char checks) + tests (`c#`, `.net`, `c++` edge cases)
      → **Done:** `pub fn has_term_cv(&str, &str) -> bool` in `crates/jf-core/src/text.rs`; `has_term` was
      refactored onto a shared private `match_term(term, text, cv)` + `cv_glue(c)` (`+`, `#`, `.`) so both
      rules share one boundary engine. Left boundary = not a word char AND (cv mode) not `+`/`#`/`.` — the
      old cvparse.py `has` look-behind `(?<![\w+#.])`; its `\w` includes digits and `_`, broader than the
      spec's "letter", so the old code is the reference. The block is LEFT-only: `c` still hits `c#`/`c++`
      at a token start; a hyphen is not glue (`objective-c` hits `c`); the whole-word tail, both-sides
      normalisation and the empty-term quirk are identical to `has_term`. 3 tests (glue blocks with
      job-rule contrast, C-family taxonomy edge cases `c#`/`.net`/`c++` from the old TAXONOMY, both-sides
      normalisation). jf-core now has 45. Gotcha: clippy `nonminimal_bool` fires on `!a && !(b && c)` —
      write `!(a || b && c)`.
- [x] **1.2.4** `slug_words(url)` + test
      → **Done:** `pub fn slug_words(&str) -> String` in `crates/jf-core/src/text.rs` + private `url_path`
      and `is_slug_separator`. Port of the old one-liner `re.sub(r"[-/\d]+", " ", urlparse(url).path).strip()`:
      path only (cut at `?`/`#`), runs of `-`/`/`/digits → one space, stripped; dots and case survive (the old
      callers do `.title()` or `norm` later). No `url` crate dep — `url_path` mirrors `urlparse().path` for the
      absolute http(s) job URLs (path after the authority; scheme-less strings taken whole, as urlparse does;
      `scheme:` forms never occur in job links). Python `\d` was Unicode Nd; the std proxy is `char::is_numeric`
      (Numeric property Nd∪No∪Nl) — splits at least everywhere the old class did. 2 tests (real site slugs,
      query/fragment cut, dot survival; empty/absent path, scheme-less input, Unicode digits). jf-core now
      has 47. **Sub-phase 1.2 complete.** Gotcha: the first `url_path` draft skipped to the first `/` even
      without `://`, dropping the host-ish prefix urlparse keeps — scheme-less inputs need the whole string.

**1.3 Query/skill parser** (spec §8.1)
- [x] **1.3.1** Separator split: whitespace, `,`, `;` + quote pairs `"…"`, `“…”`, `„…“`, `«…»`, `‟…”` + tests for
      each quote style
      → **Done:** `pub fn split_items(&str) -> SplitItems { items, unclosed_quote }` in the new
      `crates/jf-core/src/query.rs` (registered in lib.rs) — the splitting stage of the old app's
      `parseKeywords` (ui.html `Q_OPEN`/`Q_CLOSE`), ported as-is. Separators = whitespace / `,` / `;`
      (JS `\s` includes U+FEFF, Rust `is_whitespace` does not → FEFF added explicitly; Rust also
      counts NEL, a harmless superset). Closer table: `"`→`"`; `“`→`”`/`"`; `„`→`“`/`”`/`"` (the LT
      „…“ pair); `«`→`»`/`"`; `‟`→`”`/`"` — the old app appended `'"'` to **every** closer set, so a
      straight `"` closes any phrase (kept). An unclosed opener sets the flag and swallows the rest
      of the text into its item; the scan stops at the FIRST closer, so a quote inside a phrase ends
      it (`«a "b" c»` → `a `, `b`, ` c»` + flag) — old behaviour kept. Items are RAW (whitespace
      inside preserved; collapse/dedupe/truncate/cap + `UNCLOSED_QUOTE`/`OVER_MAX` warnings = 1.3.2);
      empty slices (`""`, `,,`) never become items (old `if (w && …)` guard). 7 tests (every quote
      style, mixed input, straight-quote closers, unclosed swallowing, inner-quote quirk, raw
      preservation). jf-core now 54.
- [x] **1.3.2** Collapse spaces, case-insensitive dedupe, truncate to 60, cap at max; warnings `UNCLOSED_QUOTE`,
      `OVER_MAX` + tests (mixed separators, unclosed quote, over-max)
      → **Done:** `pub fn parse_queries(&str, max) -> ParsedQueries { items, total, warnings }` +
      `QueryWarning { UnclosedQuote, OverMax }` with stable `code()`s (settings.rs pattern) in
      `query.rs`. `collapse_spaces` (old `w.replace(/\s+/g," ").trim()` in one pass; `is_separator`
      refactored onto a shared `is_whitespace_like`) — note bare words never contain whitespace (the
      splitter breaks them at it), so collapsing only acts on quoted-phrase contents; whitespace-only
      phrases drop. Dedupe key = the **full** collapsed item lowercased, first wins — so items
      differing only after char 60 both survive and truncate to the same prefix (old push semantics).
      Truncation is character-based (`MAX_ITEM_CHARS = 60`; spec says "chars", the old JS `slice(0,60)`
      counted UTF-16 units — documented). `total` = pre-cap count; `OVER_MAX` iff `total > max`
      (exactly max does not warn); warnings emitted in declaration order (old preview rendered the
      unclosed note first). 7 tests (mixed separators + collapse/trim, dedupe incl. the >60-char key
      subtlety, 60-char truncation with LT diacritics, cap + total + boundary, unclosed warning, both
      warnings in order, stable codes). jf-core now 61.
- [x] **1.3.3** `display()`: multi-word items in quotes + test
      → **Done:** `pub fn display(&[String]) -> String` in `query.rs` — the old app's
      `formatKeywords`: an item containing whitespace (`is_whitespace_like`, the module's JS-`\s`
      notion) is wrapped in **straight** quotes, single-word items stay bare, joined with single
      spaces. Takes a plain list (the old call sites pass config lists, e.g.
      `formatKeywords(c.keywords)`), not `ParsedQueries`. No escaping: parsed items never contain a
      straight `"` (every closer set includes it), so a quoted item always re-parses to itself —
      covered by a parse → display → parse round-trip test. 2 tests (quoting/joining + empty list,
      round trip). jf-core now 63. **Sub-phase 1.3 complete.**

**1.4 Salary** (spec §6.3)
- [x] **1.4.1** `parse_salary(text) -> Option<RawSalary{lo,hi,net,period,currency}>`: ranges, `Nuo`, thousands
      separators `. , space`, decimals dropped, ±80-char context for net (and not "neatskaičius") and period + tests
      → **Done:** `pub fn parse_salary(&str) -> Option<RawSalary>` + `pub enum SalaryPeriod{Month,Year,Hour}` in the
      new `crates/jf-core/src/salary.rs` (registered in `lib.rs`). Faithful port of the old `jobscan.py`
      `parse_salary`: preprocess with `THOUSANDS` `(\d)[.,](\d{3})`→`$1$2` then `DECIMALS` `(\d)[.,]\d{2}\b`→`$1`;
      search `SAL_PRE` (`€`-prefix, `[\d\s]{2,7}`) then `SAL_SUF` (suffix, `[\d\s]{2,6}`, `(?i)` for `eur`);
      `lo`/`hi` from the captured groups (whitespace stripped, `hi` defaults to `lo`); ±80-**char** context window
      (byte↔char conversion, since the regex crate gives byte offsets but the old code sliced by char); net =
      `"neatskaic"` not in context **and** a net keyword (`atskaicius|i rankas|\bneto\b|\bnet\b|after tax`) matches;
      period = year → hour → month precedence. `currency` is always `None` (text-parsed matches are `€`/`eur` tokens;
      `to_monthly_gross` defaults to EUR). Regexes compiled once into `LazyLock` statics (mirroring the old
      module-level `re.compile`). 11 tests (the §6.3/old-suite format cases, net + "neatskaic" block, year/hour/month
      period, `,`/`.`/space thousands, dropped decimals incl. the "4,00"→None degenerate case, en dash, case-
      insensitive `eur`, empty input, currency=None, and the "4,000,000"→"4000,000"→SAL_SUF-matches-"000"→lo=0 quirk).
      jf-core now 74.
- [x] **1.4.2** `from_api(min,max,period,currency)`: default USD, year if >15 000 + test
      → **Done:** `pub fn from_api(&Value, &Value, Option<&str>, Option<&str>) -> Option<RawSalary>` + `pub fn
      api_number(&Value) -> Option<f64>` in `crates/jf-core/src/salary.rs`. Port of the old `mk_sal` + `_num`: bounds
      are raw JSON values (numbers, or strings with `,` removed); only finite values > 0 count (NaN/inf rejected — the
      old `int(inf)` would crash). A missing bound copies the other, both missing → `None`. Period: lowercased text
      containing "hour" → hour, "month" → month, other non-empty → year; none → year iff `lo > 15 000`. Currency
      absent/empty → `USD`; always `net: false`; amounts truncated to whole units (saturating `u32`). 2 tests.
      jf-core now 76.
- [x] **1.4.3** `to_monthly_gross(raw, cfg) -> Option<(lo,hi,net)>`: FX table (unknown → None), year ÷12, hour ×168,
      "monthly" >15 000 treated as yearly, net × net_to_gross, accept 300–60 000 + tests
      → **Done:** `pub fn to_monthly_gross(&RawSalary, &Config) -> Option<MonthlyGross{lo,hi,net}>` in
      `crates/jf-core/src/salary.rs` (named struct instead of a tuple). Port of the old `to_monthly_gross`, same order:
      currency (absent → EUR, uppercased) via `fx_to_eur`, unknown → `None`; year ÷12, hour ×168, "monthly" > 15 000
      **after FX** → ÷12; net × `salary.net_to_gross`; only `lo` is range-checked (300–60 000 inclusive), `hi` is
      raised to `lo` but not checked. Rounding is half-to-even (`round_ties_even`) to match Python's `round`.
      5 tests (spec §15 net 2000–2600 → 3300–4290 and yearly 60–72k → 5000–6000; currency/FX/unknown; periods incl.
      the post-FX 15 000 edge; range edges; banker's rounding). jf-core now 81.
- [x] **1.4.4** `salary_filter`, `salary_score` (incl. `include_unknown` / `unknown_score`) + tests: every case in
      spec §15 (hour/year/net/unknown currency/out-of-range)
      → **Done:** `pub fn salary_filter(Option<&MonthlyGross>, &SalaryConfig) -> Result<(), SalaryDrop>` +
      `pub fn salary_score(Option<&MonthlyGross>, &SalaryConfig) -> f64` + `pub enum SalaryDrop{OutOfRange,NotStated}`
      (`key()` = the stored English reasons "salary out of range" / "salary not stated") in `salary.rs`. Port of the
      old scan-loop block: out of range iff `(min > 0 && hi < min) || (max > 0 && lo > max)` (limits inclusive); no
      salary → `NotStated` unless `include_unknown`. Score = `(mid − min) / max(1, target − min)` clamped 0–1, 1.0 if
      `target ≤ min`, `unknown_score` with no salary. 4 tests (range edges + 0 = no limit, unknown show/hide, score
      cases incl. clamping, target ≤ min and the divisor floor, end-to-end hour/year/net/unknown-currency/
      out-of-range). jf-core now 85. **Sub-phase 1.4 complete.**

**1.5 Location / eligibility** (spec §6.4)
- [x] **1.5.1** `eu_eligibility(geo) -> Option<f64>`: the rules and values from spec §6.4, including CET/EET/UTC+0…+3
      + tests (Europe 1.0, Lithuania 1.0, Worldwide 0.8, United States → None, "UTC+2" 0.8, empty 0.6)
      → **Done:** `pub fn eu_eligibility(&str) -> Option<f64>` in the new `crates/jf-core/src/location.rs` (registered
      in `lib.rs`). Port of the old regex cascade on the `norm`-ed, trimmed text: empty/`?`/`remote` 0.6 →
      `lithuan|lietuv|baltic` 1.0 → `europe|emea|\beea\b|\beu\b|european union` 1.0 → `worldwide|anywhere|global|
      \bworld\b` 0.8 → `\b(cet|cest|eet|eest)\b|(utc|gmt)\s*\+\s*[0-3]\b` 0.8 → else `None`. The strict-mode drop /
      0.2 fallback stays with the engine. The constant-regex `compile` helper moved from `salary.rs` to
      `text.rs` (`pub(crate)`) so both modules share it. 4 tests (plan cases; unstated; region variants and
      whole-word guards; time zones incl. UTC+4/UTC+10/GMT-5 rejected). jf-core now 89.
- [x] **1.5.2** `lt_location_score(job, cfg)`: stems in title/details/first 3 000 chars of description/URL + test
      → **Done:** `pub fn lt_location_score(&JobText, &Config) -> f64` in `location.rs`, plus a new borrowed
      `pub struct JobText<'a>{title,details,description,url}` in `crates/jf-core/src/job.rs` (scoring input, keeps
      jf-core free of storage types; 1.6 reuses it). Port of the old scan loop's LT `s_loc`: join title + details +
      first 3 000 **chars** of the description + URL, `norm`, 1.0 if any `cfg.locations` stem `has_term`s, else 0.0;
      empty list → 1.0 (old `not locs`). The CV city stem is already in `locations` via the CV profile patch.
      4 tests. jf-core now 93. **Sub-phase 1.5 complete.**

**1.6 Fit analysis** (spec §6.2)
- [x] **1.6.1** Role scoring (1.0 / 0.6 / 0.3 / 0.2 / 0) + test
      → **Done:** new `crates/jf-core/src/fit.rs` (registered in `lib.rs`): `pub fn title_text(&JobText) -> String`
      (old `analyze`'s `title` = `norm(title + " " + slug_words(url))`), `pub fn role_score(&str, &ProfileConfig) ->
      f64` (target role 1.0 → role+domain word 0.6 → role word 0.3 → domain word 0.2 → 0) and the shared
      `pub(crate) fn any_term(&[String], &str)`. Deliberate deviation: **blank list entries are skipped** —
      `has_term("")` matches any text with a word char (old quirk), so a stray empty entry would hit every job (the
      old app already filtered blank custom skills). 4 tests. jf-core now 97.
- [x] **1.6.2** Skill scoring: group coverage + custom coverage averaging, `matched{group→terms≤4}`, `missing`,
      `custom_hits` + test (custom skills raise fit and 4 custom hits are found — spec §15)
      → **Done:** `pub fn job_text(&JobText) -> String` (norm of title + company + details + description; `company`
      field added to `JobText`) and `pub fn skill_score(&str, &ProfileConfig) -> SkillMatch{score, matched, missing,
      custom_hits}` in `fit.rs`. Port of the old `analyze` step 2: group coverage = matched / max(1, for_full) capped
      at 1, ≤4 hit terms per group (list order); non-blank custom skills → custom coverage = hits / max(1, min(count,
      custom_for_full)) capped, averaged with group coverage (custom alone if no groups). `matched`/`missing` follow
      the `BTreeMap` key order (config already stores groups that way). Blank terms never hit (shared
      `term_hits`). 4 tests incl. the spec §15 / old-suite custom-skills case (score rises, 4 hits). jf-core now 101.
- [x] **1.6.3** Language (penalty patterns → 0 + flag, bonus → 1.0, else 0.5), seniority (1.0/0.4/0.6), red-flag
      penalties unless role = 1.0, "title-only analysis" flag + tests (red flag; language penalty)
      → **Done:** in `fit.rs`: `pub enum FitFlag{LanguageRequired(lang), BelowLevel, RedFlag(name), TitleOnly}` with
      `text()` = the old stored strings; `pub struct LanguageRules` (penalty patterns compiled **once per profile**,
      reused per job — compiling the Unicode `[\w\s,/-]{0,25}` pattern costs ms) with `penalty_hit(text)` = old
      `lang_penalty_hit` (first language in **list** order; level word ≤25 chars before, or `<lang>\w*[\s-]+
      (speaking|language|kalb|speaker|required)`); `language_score` (0 + flag / bonus 1.0 / 0.5), `seniority_score`
      (1.0 / 0.4 + BelowLevel / 0.6), `red_flags(title, profile, role)` (category names, none when role ≥ 1.0),
      `is_title_only(job)` (empty description). Deviations: language text is `regex::escape`d (old inserted it raw),
      and an uncompilable entry is skipped, not a panic. 5 tests. jf-core now 106.
- [x] **1.6.4** `analyze(job, cfg) -> Analysis{fit, role, skills, lang, sen, matched, missing, custom_hits, flags}`
      assembled from 1.6.1–1.6.3, weights from `profile.fit_weights`, clamp 0–1 + test
      → **Done:** `pub struct Analysis{fit, role, skills, language, seniority, matched, missing, custom_hits, flags:
      Vec<FitFlag>}`, `pub struct FitAnalyzer<'a>` (`new(&ProfileConfig)` compiles `LanguageRules` once; `analyze(&JobText)`)
      and the convenience `pub fn analyze(&JobText, &Config)` in `fit.rs`. Old `analyze` order: title text (title + slug)
      for role/seniority/red flags, job text for skills/language; fit = weighted sum − `red_flag_penalty` × categories
      hit, clamped 0–1; flags = language, seniority, red flags, title-only. The engine should build **one**
      `FitAnalyzer` per scan (debug-build compile of the 16 default language patterns is ~50 ms; release a few ms).
      5 tests (spec §15 custom-skills-raise-fit, weighted sum + custom weights, red-flag penalty + target-role
      suppression, language penalty + flag order, clamp). jf-core now 111.
- [x] **1.6.5** Quick title score for detail-page selection (spec §5 step 6) + test
      → **Done:** `pub fn quick_title_score(&JobText, &Config) -> u32` in `fit.rs` — old `quick_title_score` on the
      title text (title + slug): 3 for a target role, +1 role word, +1 domain word, +1 per `keywords` entry found
      (blank entries skipped). 1 test. jf-core now 112. **Sub-phase 1.6 complete.**

**1.7 AHP + TOPSIS** (spec §6.5)
- [x] **1.7.1** `ahp_weights(matrix) -> (w, λmax, CI, CR)` using the geometric mean and the RI table for n=3…8 +
      tests (weights sum to 1, CR < 0.10, default weights ≈ 57.1/28.6/14.3 %)
      → **Done:** new `crates/jf-core/src/rank.rs` (registered in `lib.rs`): `pub fn ahp_weights<R: AsRef<[f64]>>(&[R])
      -> Option<Ahp{weights, lambda_max, ci, cr}>` + `Ahp::is_consistent()` (CR < `CONSISTENT_CR` 0.10). Port of the
      old `ahp_weights`: row geometric means normalised; λmax = mean of (M·w)ᵢ/wᵢ; CI = (λ−n)/(n−1) (0 for n=1);
      CR = CI/RI with RI for n=1…8 (0 where RI is 0/unknown). Generic over row type, so the config's `[[f64;3];3]`
      and a future n×n editor both fit. Deviation: empty / non-square / non-finite / ≤0 entries → `None` (old app
      would crash or give NaN). 4 tests (default 57.1/28.6/14.3 % with λ=3, CI=CR=0; inconsistent matrix; n = 1, 2,
      4, 9; invalid inputs). jf-core now 116.
- [x] **1.7.2** `topsis_abs(vec, w)` with ideal 1, anti-ideal 0, weighted Euclidean + bounds tests
      → **Done:** `pub fn topsis_abs(&[f64], &[f64]) -> f64` in `rank.rs` — old `topsis_abs`: d⁺ = ‖w·(1−x)‖,
      d⁻ = ‖w·x‖, score = d⁻/(d⁺+d⁻), 0.0 when both are 0; pairs by position (old `zip` truncation). 3 tests (spec §15
      bounds; midpoint 0.5, hand-computed case, weighting/monotonicity, zero weights; all-0.5 job = `min_score`
      under the default AHP weights). jf-core now 119.
- [x] **1.7.3** `evaluate(pool, cfg, seen, now)`: shown/drop_reason (`remote only for: …`, `salary out of range`,
      `salary not stated`, `below threshold`), is_new, recent (`new_window_hours`), sort by score desc, stats + test
      → **Done:** new `crates/jf-core/src/evaluate.rs` (registered in `lib.rs`): `pub fn evaluate<T: Ord + Clone>(&[PoolJob],
      &Config, seen: &HashMap<String, T>, now: &T, window_start: &T) -> Evaluation<T>{jobs, shown, stats, ahp}` with
      `PoolJob{id, region, geo, text: JobText, salary: Option<&RawSalary>}`, `EvaluatedJob{analysis, salary,
      salary_score?, location_score?, score?, first_seen, is_new, recent, drop}`, `DropReason{RemoteOnlyFor(geo ≤60
      chars), Salary(SalaryDrop), BelowThreshold}` (`text()` = old strings), `EvalStats{cut_geo, cut_salary,
      cut_score, shown, new, recent}`. Old `evaluate` order kept: analysis for every job (one `FitAnalyzer`) → source
      salary else `parse_salary(details + " " + title)` → monthly gross → salary filter → EU eligibility (strict drop
      / 0.2) or LT location score → TOPSIS → thresholds; `shown` = indices sorted by score desc, stable (ties keep pool
      order, like Python's `sort(reverse=True)`). Design: no clock in jf-core, so timestamps are a generic `Ord` type
      and the caller passes `window_start = now − new_window_hours` (old ISO-string comparison works as-is); scores
      a filter stopped short of are `None` (old: unset → 0 in the DB). Deviations: TOPSIS values follow
      `cfg.criteria` order (identical for the default); an invalid `ahp_matrix` falls back to the default weights
      4/7, 2/7, 1/7. 7 tests. jf-core now 126.

**Phase 1 acceptance — met (2026-12-07):** spec §15 salary (1.4.1/1.4.3), AHP/TOPSIS (1.7.1/1.7.2), eligibility
(1.5.1) and custom-skills (1.6.2/1.6.4) tests pass; jf-core deps are regex/serde/serde_json/thiserror/
unicode-normalization only (the overrides store's `std::fs` is the documented exception); `cargo llvm-cov -p jf-core`
= **99.5 % lines** (≥ 85 %).

**Acceptance:** all spec §15 tests for salary, AHP/TOPSIS, eligibility and custom skills pass. `jf-core` has no
I/O dependencies. Coverage of `jf-core` ≥ 85 % (cargo-llvm-cov).

---

### Phase 2 — `jf-store`: SQLite (parallel with Phase 1/3)

- [x] **2.1** Open `jobs.db` in WAL mode with `busy_timeout`; migration runner keyed on `PRAGMA user_version`;
      ISO-8601 local-time helpers with seconds (`chrono::Local`); explicit `close()` so reset can delete the file on
      Windows + tests
      → **Done:** `crates/jf-store/src/lib.rs`: `Store::open(&Path)` (read-write+create, `busy_timeout` 10 s,
      `journal_mode = WAL`, then migrate), private `migrate` over `MIGRATIONS: &[&str]` (entry i = `user_version`
      i → i+1; each migration + its version bump in one transaction; a file newer than the build →
      `StoreError::SchemaTooNew`), `user_version()`, `close(self)`; `StoreError{Sqlite, SchemaTooNew}` with stable
      `code()`s `DB_ERROR` / `DB_TOO_NEW`. `crates/jf-store/src/time.rs`: `to_iso` / `from_iso` / `now_iso` with the
      fixed `%Y-%m-%dT%H:%M:%S` format (old `isoformat(timespec="seconds")`; such strings sort chronologically,
      which is what `jf_core::evaluate`'s generic timestamp relies on). New deps: `rusqlite 0.40` (bundled),
      `chrono 0.4` (clock, no defaults), `thiserror`; dev `tempfile`. `MIGRATIONS` is empty until 2.2. 7 tests
      (WAL + timeout, incremental migrations, rollback of a failed migration, newer schema refused, files deletable
      after `close`, ISO helpers).
- [x] **2.2** Schema v1 exactly as spec §2.3: `jobs`, `runs`, `results` (PK `(run_id, job_id)`, index `job_id`)
      → **Done:** `SCHEMA_V1` = `MIGRATIONS[0]` in `jf-store/src/lib.rs`: the old app's tables column for column and
      with its declared types (`description`/`salary_json`/`fetched_at`, which the old app `ALTER`ed in later, are
      inline), `results` PK `(run_id, job_id)`, `ix_results_job`, `runs.id` AUTOINCREMENT. 1 test comparing
      `PRAGMA table_info` names + types for all three tables, the PK, the index and autoincrement. jf-store 8 tests.
- [x] **2.3** Upsert job: update `last_seen`; keep existing `description`/`salary_json`/`fetched_at` if set;
      truncation limits (title 200, company 120, details 400, description 12 000) + test
      → **Done:** `crates/jf-store/src/jobs.rs`: `pub struct JobRow<'a>{id, site, url, title, company, details,
      description: Option<&str>, salary_json: Option<&str>}` + `Store::upsert_jobs(&mut self, &[JobRow], now)` — one
      transaction, the old `INSERT … ON CONFLICT(id) DO UPDATE SET last_seen, description/salary_json/fetched_at =
      COALESCE(existing, new)`; listing fields keep their first-seen values (old behaviour); `fetched_at = now` iff a
      description comes with the row; an empty description counts as none. Limits `MAX_TITLE` 200 / `MAX_COMPANY`
      120 / `MAX_DETAILS` 400 / `MAX_DESCRIPTION` 12 000, cut by **characters**. The store keeps `salary_json`
      opaque (the engine serialises the raw salary). 2 tests. jf-store 10 tests.
- [x] **2.4** Runs: create `running`, finish with `done` + stats + sources JSON, mark `interrupted` + test
      (interrupted marking)
      → **Done:** `crates/jf-store/src/runs.rs`: `pub enum RunStatus{Running, Done, Interrupted}` (`as_str()`),
      `Store::create_run(started, regions) -> id` (status `running`), `finish_run(id, finished, status, stats_json,
      sources_json) -> bool` (false = unknown id; status is a parameter, like the old `save_results(status=…)`),
      `mark_interrupted() -> count` (status only, no invented end time; to be called only while holding the scan
      lock). Stats/sources stay opaque JSON text (engine-owned types). 2 tests. jf-store 12 tests.
- [x] **2.5** Results: bulk insert in one transaction + test
      → **Done:** `crates/jf-store/src/results.rs`: `pub struct ResultRow<'a>{job_id, score, fit, sal_lo, sal_hi,
      sal_net, shown, is_new, drop_reason, region, geo, analysis_json}` + `Store::insert_results(&mut self, run_id,
      &[ResultRow])` (one transaction, all or nothing), built on `pub(crate) insert_results_on(&Connection, …)` so 6.6
      can put jobs + results + finish-run in a single transaction. Old `save_results` details kept: `INSERT OR
      REPLACE`, score/fit rounded to 4 decimals, booleans 0/1, unknown salary → NULLs. 2 tests (round trip;
      atomicity via an aborting trigger + replace semantics). jf-store 14 tests.
- [x] **2.6** Queries: latest done run; results of run (+ job join) + tests
      → **Done:** new `crates/jf-store/src/queries.rs`: `RunInfo`, `StoredResult`, `JobListing`, `ResultWithJob` (owned
      read types; NULL text → "" since the old app wrote NULLs) + `Store::latest_done_run()`, `get_run(id)`,
      `run_results(run_id)` (shown rows joined with `jobs`, `ORDER BY is_new DESC, score DESC` — old `api_results`).
      Shared `pub(crate)` row readers `result_with_job` / `run_info` + test helpers (`store`, `add_jobs`, `add_run`)
      for 2.7–2.8. 2 tests. jf-store 16 tests.
- [x] **2.7** Queries: summary (last 30 runs, totals: distinct jobs ever shown, jobs in DB, scans total) and chart
      (last 20 done) + tests
      → **Done:** in `queries.rs`: `Store::summary() -> Summary{runs (last `SUMMARY_RUNS` 30, any status, newest first),
      latest_run, totals: Totals{jobs_total, matched_total (distinct jobs ever shown), runs_total (done)},
      latest_sources_json}` (old `api_summary` minus app state / empty-profile, which belong to the app layer) and
      `Store::chart() -> Vec<ChartPoint{run_id, started, shown, new}>` (last `CHART_RUNS` 20 done runs, oldest first;
      shown/new counted from `results`, so no stats-JSON parsing in the store). Counts are `i64` (SQLite's integer
      type). 2 tests. jf-store 18 tests.
- [x] **2.8** Queries: full history (every job ever shown, latest shown result, count of runs matched, present in
      last run); known ids + `first_seen`; cached descriptions; jobs of a run (for rescore) + tests
      (history aggregation)
      → **Done:** in `queries.rs`: `Store::history() -> Vec<HistoryRow{latest: ResultWithJob, times_matched, in_latest}>`
      (old `api_history`: each job's latest **shown** result, shown-count, collected by the newest done run; best
      score first), `known_jobs() -> HashMap<id, first_seen>` (the `seen` map for `jf_core::evaluate`),
      `cached_details() -> HashMap<id, CachedDetail{description, salary_json}>`, `run_jobs(run_id) -> Vec<RunJob>`
      (every job of a run, shown or not, in insert order, with the fields the old `rescore` read). 3 tests (history
      aggregation incl. an interrupted run not counting as latest; known/cached; jobs of a run). jf-store 21 tests.

All tests run against a temp DB.

**Acceptance:** repository tests pass on all CI OSes. The schema matches spec §2.3 column for column.

**Status (2026-12-07):** all tasks done; the schema test (2.2) passes and 21 jf-store tests pass locally on macOS.
**Pending:** the cross-OS half of the acceptance — a manual `gh workflow run ci.yml` (D25) for Windows/Linux.

---

### Phase 3 — `jf-net`: polite fetching (parallel with Phase 1/2)

- [x] **3.1** `Clock` trait (real + fake) for sleeps and now + fake-clock test helpers
      → **Done:** `crates/jf-net/src/clock.rs`: `pub trait Clock: Send + Sync { now() -> tokio::time::Instant; wall() ->
      DateTime<Utc>; sleep(Duration) -> Sleep }` (boxed future, so `Arc<dyn Clock>` works), `SystemClock`, and
      `FakeClock::new(wall_start)` with `sleeps()` / `elapsed()`. Design: both sit on **tokio time**, and tests run under
      a paused runtime (`#[tokio::test(start_paused = true)]`), so sleeps finish instantly but overlap correctly across
      concurrent tasks (a hand-stepped fake would serialise parallel hosts' sleeps). The fake's wall clock moves with
      virtual time. New deps: `tokio` (time, sync; dev + macros, rt, test-util), `chrono`. 3 tests.
- [x] **3.2** `Fetcher` trait (`get(url) -> Response{status, headers, body}`) + a `reqwest` implementation: rustls +
      `rustls-platform-verifier` (OS trust store, which covers the spec's "TLS fallback"), gzip/brotli, 25 s
      timeout (robots 15 s), desktop UA, `Accept-Language: lt,en;q=0.8`, no cookies, redirects limited
      → **Done:** `crates/jf-net/src/fetch.rs`: `pub trait Fetcher: Send + Sync { get(url, timeout) -> FetchFuture }`,
      own `Response{status, headers (lowercase, repeats joined), body}` (+ `header()`, `is_success()`; every status is
      a response — 429/503/999 handling is the limiter's job), `FetchError{BadUrl, Timeout, BodyTooLarge, Network}`
      with `code()`s, and `ReqwestFetcher::new()` — reqwest 0.13 `rustls-no-provider` + platform verifier + `ring`
      (D26), gzip/brotli/HTTP2, old `USER_AGENT`, `ACCEPT_LANGUAGE`, `PAGE_TIMEOUT` 25 s / `ROBOTS_TIMEOUT` 15 s,
      `MAX_REDIRECTS` 5, no cookie store, body capped at `MAX_BODY_BYTES` 10 MB, charset from `Content-Type` via
      `encoding_rs` (windows-1257 etc.; unknown → UTF-8, lossy). 6 tests against a one-shot 127.0.0.1 server
      (headers out, status/headers/body back, 429 as a response, windows-1257, timeout, bad URL / refused, charset
      parsing). Redirect pinning for custom portals is 3.8.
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

**4.2 Built-in sources** (spec §3.1, URLs and regexes ported from old `SITES`/`API`) — each task ships its own
fixture in `fixtures/sources/<site>/` (a saved listing + detail page, anonymised) and a parser snapshot test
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

**5.2 Parsing** (spec §7.2, constants ported from old `cvparse.py`)
- [ ] **5.2.1** Port the constant data: `TAXONOMY` (15 groups), `LANGS` (16), `CITIES` (11), `ROLE_NOUNS`,
      `CLEVEL`, `PENALTY_POOL`, `NORDIC` + tests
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
      cancellation token (used only for app-level fatal errors; the user can't cancel, matching the old behaviour)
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

- [ ] **10.1** Port the ~190 keys from old `ui.html` `I18N` (en/lt/ru) + menu strings from `window.js` `MT` +
      notification text into `i18n/*.json`. Rename keys to a consistent `area.key` scheme. Rewrite
      platform-specific copy to be neutral. Replace "LT_Job_Scanner" with the product name.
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

## 4. Suggested order and parallelism

```
Phase 0 ──► Phase 1 ┐
            Phase 2 ├─► Phase 4 ─► Phase 6 ─► Phase 8 ─► Phase 9 ─► Phase 10 ─► Phase 11 ─► Phase 12
            Phase 3 ┘   Phase 5 ─────────────┘  ▲
                        Phase 7 ────────────────┘
```

Rough effort (one developer, with AI assistance): P0 2–3 d · P1 4–5 d · P2 1–2 d · P3 2–3 d · P4 4–5 d ·
P5 3–4 d · P6 3 d · P7 3 d · P8 4 d · P9 7–9 d · P10 2 d · P11 2–3 d · P12 4–5 d → **~6–8 weeks**.

---

## 5. Risk register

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

## 6. Traceability: spec → plan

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
