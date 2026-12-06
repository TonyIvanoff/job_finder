# JobFinder

A local, private, cross-platform (macOS / Windows / Linux) desktop app that scans job portals in Lithuania
and remote-EU job boards, matches every job against your uploaded CV, and ranks the results with
**AHP + TOPSIS**.

- **Local-first:** no account, no cloud, no telemetry. The only outbound traffic is requests to job sites.
  Your CV never leaves the machine.
- **Gentle crawling:** one request at a time per host, pauses with jitter, back-off on rate limits,
  multi-hour cooldowns, `robots.txt` for user-added portals.
- **Three interface languages:** English (default), Lithuanian, Russian.
- **Built with:** Tauri 2 (Rust backend, system webview) + Svelte 5 / TypeScript frontend + SQLite.

## Documentation

| File | Purpose |
|---|---|
| [`CROSS_PLATFORM_SPEC.md`](CROSS_PLATFORM_SPEC.md) | Source of truth for behaviour: every rule, number, default, regex and edge case. |
| [`plan.md`](plan.md) | Implementation plan, phase-by-phase progress and the Decision log. |
| [`CLAUDE.md`](CLAUDE.md) | Guidance for AI-assisted development: invariants, stack, commands, rules. |
| [`CHANGELOG.md`](CHANGELOG.md) | User-visible changes per release. |

## Development

```bash
# Backend
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all

# Frontend (from ui/)
npm install && npm run check && npm test

# Run the app with an isolated data folder
JOBFINDER_HOME=/tmp/jf cargo tauri dev
```

See the Commands section of [`CLAUDE.md`](CLAUDE.md) for the full list.

## Status

Pre-alpha. Phase 0 (repository, tooling, spikes) is complete; the core logic (`jf-core`) is next.
Work is tracked task by task in [`plan.md`](plan.md).