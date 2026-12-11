## 2. Data storage

### 2.1 Data folder

Per-user app-data folder named `JobFinder`:

| OS | Location |
|---|---|
| macOS | `~/Library/Application Support/JobFinder` |
| Windows | `%APPDATA%\JobFinder` |
| Linux | `$XDG_DATA_HOME/JobFinder` (default `~/.local/share/JobFinder`) |

- `JOBFINDER_HOME` overrides the location; used for development and tests.
- The folder is created on start. After a full reset it is left empty.
- Settings file is written **only** when the user saves something (a fresh install has no config file).
- No data is imported from anywhere else (D4).

### 2.2 Files in the data folder

| File | Purpose |
|---|---|
| `jobs.db` | SQLite database (jobs, runs, results) |
| `config.json` | User settings, deep-merged over defaults |
| `config.backup.json` | Previous settings, saved before a CV profile is applied (for "Restore previous profile") |
| `cv/cv.<ext>` | The one uploaded CV (only the latest is kept) |
| `cv_profile.json` | Parsed CV + suggested profile patch + applied flag/date |
| `cooldown.json` | Per-host "paused until" timestamps |
| `reports/jobs_<YYYY-MM-DD_HHMM>.csv`, `.html`, `reports/latest.html` | Report of each scan |
| logs | App/server log, window log, scheduled-scan log |

### 2.3 Database schema (SQLite; changes must be additive)

**`jobs`** (one row per job, ever seen)
`id TEXT PK` (`<site>:<num>`), `site`, `url`, `title`, `company`, `details`, `first_seen`, `last_seen`,
`description` (cached full text, ≤12 000 chars), `salary_json` (raw salary tuple), `fetched_at`,
`apply_url` (v3: the ad's apply / send-CV link, §3.4).

**`runs`** (scan history)
`id INTEGER PK AUTOINCREMENT`, `started`, `finished`, `regions` (e.g. `lt,eu` or `rescore`),
`status` (`running` | `done` | `interrupted`), `stats` (JSON), `sources` (JSON per-source status).

**`results`** (one row per run × job)
`run_id`, `job_id`, `score`, `fit`, `sal_lo`, `sal_hi`, `sal_net`, `shown` (0/1), `is_new` (0/1),
`drop_reason`, `region`, `geo`, `analysis` (JSON: `matched`, `missing`, `flags`, `custom`, `role`, `skills`,
`lang`, `sen`). PK `(run_id, job_id)`, index on `job_id`.

**`marks`** (v3, the user's own marks; one row per marked job)
`job_id TEXT PK`, `favourite` (0/1), `status` (`applied` | `rejected` | NULL), `status_at`, `archived_at`.
A row with nothing set is deleted.

- On app start, runs still `running` are marked `interrupted`.
- **Archive** (D63): after each scan and on app start, jobs of the Full history first seen more than 90 days
  ago get `archived_at` (favourites never; marking an archived job favourite un-archives it). "Clear archive"
  deletes the archived jobs with their results and marks.
- Dates are ISO-8601 local time with seconds.
- On upsert of a job: update `last_seen`; keep the existing `description`/`salary_json`/`fetched_at` if already set.
