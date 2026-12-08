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

## Installing

Download from the GitHub release page; check the file against `SHA256SUMS.txt` (`shasum -a 256 <file>`).
Builds are not signed yet, so the system warns on first start:

- **macOS** (11+; `aarch64` = Apple Silicon, `x86_64` = Intel): open the `.dmg`, drag JobFinder to
  Applications, start it once. When macOS blocks it, open System Settings → Privacy & Security and press
  **Open Anyway** (older macOS: right-click the app → Open). Terminal alternative:
  `xattr -dr com.apple.quarantine /Applications/JobFinder.app`.
- **Windows / Linux:** coming later.

## Releasing

Set the version in `Cargo.toml` and `ui/package.json`, rename `## [Unreleased]` in `CHANGELOG.md` to the
version, commit, then `git tag vX.Y.Z && git push origin vX.Y.Z`. `.github/workflows/release.yml` builds,
checks (`scripts/release-check.sh`: version, ≤20 MB) and uploads installers + `SHA256SUMS.txt` to a draft
release; publish the draft by hand.

## Documentation

| File | Purpose |
|---|---|
| [`spec/`](spec/README.md) | Source of truth for behaviour, one file per section. |
| [`plan.md`](plan.md) | Decisions, status and open tasks. |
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

Pre-alpha, macOS first. The macOS app works end to end (scan, CV match, ranking, schedule); Windows and Linux
follow in Phase 12. See [`plan.md`](plan.md).