# JobFinder spec

Source of truth for behaviour: rules, numbers, defaults, regexes, edge cases. One file per section; plan and code
cite "§N" / "§N.M". Read only the files a task needs. Design choices: `plan.md` Decisions (Dn).

- §0 `00-overview.md` — Product summary
- §1 `01-platform.md` — Platform targets and shell
- §2 `02-data.md` — Data storage
- §3 `03-sources.md` — Job sources
- §4 `04-fetching.md` — Polite fetching (rate limiting) — must be preserved
- §5 `05-pipeline.md` — Scan pipeline
- §6 `06-scoring.md` — Scoring and ranking
- §7 `07-cv.md` — CV upload and profile building
- §8 `08-settings.md` — Settings (editable in the UI)
- §9 `09-schedule.md` — Daily scheduled scan and notifications
- §10 `10-reports.md` — Reports (export)
- §11 `11-ui.md` — User interface
- §12 `12-cli.md` — Command line / headless
- §13 `13-reset.md` — Delete all data (full reset)
- §14 `14-security.md` — Security and privacy requirements
- §15 `15-tests.md` — Required tests (offline)
- §16 `16-limits.md` — Known limitations and ideas
- §7a `07a-cv-data.md` — CV data tables: taxonomy terms, languages, cities, role nouns, query map (plan 5.0)
