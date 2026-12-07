# CLAUDE.md

**JobFinder**: local, private desktop app (macOS first, later Windows/Linux). Scans Lithuanian and remote-EU job
boards, matches jobs to the user's CV, ranks with AHP + TOPSIS.

- Behaviour source of truth: `spec/` — one file per § (index `spec/README.md`); read only what the task needs. Plan + status: `plan.md`.
- Work one plan task at a time. When done: delete the task from `plan.md`, add one line to its Status.
- **From scratch (D27):** never read, search or refer to any other project or folder. Where the spec says
  "copy from" old files, write that data/strings yourself and note choices in plan Decisions.
- **Mac only for now (D28):** build/test on macOS; no Windows/Linux runs until Phase 12.

## Stack
Tauri 2 · Rust 2024 + tokio · Svelte 5 (runes) + TS + Vite, plain CSS · rusqlite (bundled) · reqwest + rustls
(OS trust store, `ring`) · scraper, feed-rs, serde_json · pdf-extract/lopdf, zip + quick-xml, own RTF ·
csv, askama · plugins: single-instance, dialog, notification, opener · ts-rs → `ui/src/lib/bindings/` ·
tests: cargo test (+ insta), vitest.

Crates: `jf-core` pure logic · `jf-store` SQLite · `jf-net` fetch/limiter/cooldown/robots/SSRF · `jf-sources` ·
`jf-cv` · `jf-engine` pipeline/reports · `jf-platform` data dir/scheduler/open/reset · `src-tauri` · `ui/` ·
`i18n/{en,lt,ru}.json` · `fixtures/`.

## Commands
Always set `JOBFINDER_HOME=/tmp/jf` when running the app or CLI (else the real data folder is used).
```
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo llvm-cov -p jf-core --summary-only
cd ui && npm ci && npm run check && npm test && npm run lint && npm run format:check
JOBFINDER_HOME=/tmp/jf cargo tauri dev
cargo tauri build
JOBFINDER_HOME=/tmp/jf cargo run -p jobfinder -- scan --no-open | --get k | --set k=v   # from Phase 8
```

## Invariants (never break)
- No account, cloud, telemetry or crash reporting. Only outbound traffic: job sites. CV never leaves the machine.
- Polite crawling: one request per host at a time, 4 s base + per-host pauses + ≤40 % jitter, back-off on
  429/503/999 with Retry-After, ≤2 retries, persisted cooldown, robots.txt for custom portals. Never lower
  defaults; rate settings clamp to at least the defaults.
- One scan at a time across processes (lock file). A running scan can't be closed/quit; it finishes and saves.
- Reset deletes and verifies everything the app writes; add every new artifact to reset and its test.

## Security
No local HTTP server; Tauri IPC only, main window only, strict CSP, no remote content. Site data is untrusted:
never `{@html}`, askama auto-escape. `open_target` allows only http/https URLs and fixed data-folder targets,
checked in Rust. Custom portals: SSRF guard (incl. after DNS) + robots. Uploads ≤10 MB. Never log CV text.

## Code rules
- `jf-core` and parsers are pure: no I/O, clock or globals. Time via `Clock`, HTTP via `Fetcher`.
- OS-specific code only in `jf-platform`, as pure builders taking an `Os` value. Paths via `PathBuf` helpers.
- UTF-8 everywhere; `config.json` pretty; CSV with BOM.
- `regex` has no look-behind: word-boundary rules (§6.1) use explicit char checks.
- `thiserror` in libs, `anyhow` only in `src-tauri`; UI errors carry stable codes. No `unwrap`/`expect` on
  external data. Every private item needs a doc comment (lint).
- DB changes additive only (`PRAGMA user_version`). Config: defaults in one module; `config.json` holds only
  user overrides; UI-editable keys via one whitelist.
- i18n: every user-visible string in all three JSON files; English fallback; stored values are English keys;
  platform-neutral wording.
- Tests offline; fixtures = anonymised captures (plan 4.0) or hand-written; every §15 test exists; test every new pure function.

## Process
Re-read the task's spec § first. Gates: fmt, clippy, test. Bump version + CHANGELOG for user-visible changes.
Commit only when asked.

## Names
Product `JobFinder` · id `app.jobfinder.desktop` · data folder `JobFinder` · env `JOBFINDER_HOME` · scheduler
`app.jobfinder.daily` (systemd `jobfinder-daily`). All in one constants module.
