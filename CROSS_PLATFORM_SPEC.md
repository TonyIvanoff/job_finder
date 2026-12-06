# LT_Job_Scanner — Feature Specification for a Cross-Platform Rewrite

This is the source of truth for rebuilding LT_Job_Scanner as a **new, separate project**: a desktop app for
**macOS, Windows and Linux** on a new tech stack. It lists everything the current app (v6.7, Python stdlib +
vanilla JS + macOS JXA window) does, described so it does not depend on any particular stack.

Each section says **what** the feature does and the **exact rules, numbers and edge cases** of today's behaviour,
so the new app can match it. Items marked **[NEW]** are not in the current app: they are gaps or platform needs
the rewrite should cover. Items marked **[DECIDE]** are open choices for the new project.

---

## 0. Product summary

A local, private desktop app for one person looking for a job. It:

1. **Scans job portals** in Lithuania and remote jobs open to EU residents, slowly and politely.
2. **Opens the full description** of the most promising jobs.
3. **Scores each job against the user's CV/profile** (fit), salary and location.
4. **Ranks jobs** with **AHP** (criteria weights) and **TOPSIS** (absolute ideal = 1, anti-ideal = 0).
5. **Stores everything locally** (scan history, jobs, results) and shows **new** jobs first, then **history**.
6. **Builds the search profile from an uploaded CV** (titles, skills, languages, years, seniority, city).

Principles to keep:

- **Local-first and private.** No account, no cloud, no telemetry. The only network traffic is requests to job sites.
  The CV never leaves the machine.
- **Gentle crawling.** One request at a time per host, pauses with jitter, back-off on 429/503/999, multi-hour
  cooldown saved to disk, `robots.txt` respected for user-added portals.
- **Three interface languages:** English (default), Lithuanian, Russian.
- **Full reset** that deletes every trace the app left and **verifies** that nothing remains.

---

## 1. Platform targets and shell

| Area | Requirement |
|---|---|
| OS | macOS (Apple Silicon + Intel), Windows 10/11, Linux (at least Ubuntu/Debian/Fedora, x64) |
| Window | Native app window (min size 820×560, default ~1240×860, size/position remembered between launches) |
| App menu | File/Scan/View/Language/Files menus (see §11). On macOS the system menu bar; on Windows/Linux an in-window menu or equivalent. |
| Tray / menu bar icon | Icon shown while the app runs, with menu: *Show window · Scan now · Quit*. macOS menu bar, Windows system tray, Linux tray where supported. |
| Close behaviour | Closing the main window quits the app (current). **[DECIDE]** keep that, or minimise to tray while a scan runs. A running scan must always finish and save its results; it must not be lost by closing the window. |
| Single instance | **[NEW]** A second launch focuses the existing window instead of starting a second copy. |
| Icon | App icon for all platforms (`.icns`, `.ico`, `.png` set). |
| Packaging | Signed installers where possible: macOS `.dmg`/`.zip`, Windows installer (`.msi`/`.exe`), Linux AppImage and/or `.deb`. **[DECIDE]** code signing / notarisation. |
| Auto-update | **[NEW, optional]** Check for new releases on GitHub. |
| Runtime deps | The user must not have to install Python or anything else. |
| Headless mode | The app can run a scan with no window (used by the daily schedule and the CLI, §12). |

---

## 2. Data storage

### 2.1 Data folder

Per-user app-data folder named `LT_Job_Scanner`:

| OS | Location |
|---|---|
| macOS | `~/Library/Application Support/LT_Job_Scanner` |
| Windows | `%APPDATA%\LT_Job_Scanner` (or `%LOCALAPPDATA%`) |
| Linux | `$XDG_DATA_HOME/LT_Job_Scanner` (default `~/.local/share/LT_Job_Scanner`) |

- An environment variable (currently `LTJS_HOME`) overrides the location; used for development and tests.
- The folder is created on start. After a full reset it is left empty.
- Settings file is written **only** when the user saves something (a fresh install has no config file).
- **[DECIDE]** Migration: import data from the old app's folder (`~/Library/Application Support/LT_Job_Scanner`)
  on first launch of the new app on macOS: `jobs.db`, `config.json`, `cv/`, `cv_profile.json`.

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
`description` (cached full text, ≤12 000 chars), `salary_json` (raw salary tuple), `fetched_at`.

**`runs`** (scan history)
`id INTEGER PK AUTOINCREMENT`, `started`, `finished`, `regions` (e.g. `lt,eu` or `rescore`),
`status` (`running` | `done` | `interrupted`), `stats` (JSON), `sources` (JSON per-source status).

**`results`** (one row per run × job)
`run_id`, `job_id`, `score`, `fit`, `sal_lo`, `sal_hi`, `sal_net`, `shown` (0/1), `is_new` (0/1),
`drop_reason`, `region`, `geo`, `analysis` (JSON: `matched`, `missing`, `flags`, `custom`, `role`, `skills`,
`lang`, `sen`). PK `(run_id, job_id)`, index on `job_id`.

- On app start, runs still `running` are marked `interrupted`.
- Dates are ISO-8601 local time with seconds.
- On upsert of a job: update `last_seen`; keep the existing `description`/`salary_json`/`fetched_at` if already set.

---

## 3. Job sources

### 3.1 Built-in sources

Region `lt` = Lithuania (any work format). Region `eu` = remote, open to EU/Lithuania.

| Key | Site | Region | Type | How |
|---|---|---|---|---|
| `linkedin` | LinkedIn (public guest search, no login) | lt | HTML | `https://www.linkedin.com/jobs-guest/jobs/api/seeMoreJobPostings/search?keywords={kw}&location={loc}&f_TPR=r604800&start={offset}`, step 10; detail page `…/jobs-guest/jobs/api/jobPosting/{num}` |
| `cvbankas` | cvbankas.lt | lt | HTML | `https://www.cvbankas.lt/?keyw={kw}&page={page}`; link `^https?://(www.)?cvbankas.lt/<slug>/(\d+-\d+)/?$` |
| `cvonline` | cvonline.lt | lt | HTML | `https://www.cvonline.lt/lt/search?keywords%5B0%5D={kw}&offset={offset}`, step 20; link `/vacancy/(\d+)/(company-slug)/` (company taken from the slug) |
| `cvmarket` | cvmarket.lt | lt | HTML | `https://www.cvmarket.lt/joboffers.php?keyword={kw}&start={offset}`, step 25; link `<slug>-(\d{6,})` |
| `cvlt` | cv.lt | lt | HTML | `https://www.cv.lt/jobs?keyword={kw}&start={offset}`, step 25; link `<slug>-(\d{7,})` |
| `linkedin_eu` | LinkedIn, location "European Union" + Remote filter (`f_WT=2`) | eu | HTML | as `linkedin` |
| `jobicy` | Jobicy | eu | JSON API, per keyword | `https://jobicy.com/api/v2/remote-jobs?count=50&geo=europe&tag={kw}` |
| `himalayas` | Himalayas | eu | JSON API, per keyword | `https://himalayas.app/jobs/api/search?q={kw}`; geo from `locationRestrictions` or "Worldwide (UTC±…)" from timezone restrictions |
| `remoteok` | Remote OK | eu | JSON feed, once | `https://remoteok.com/api`; salary min/max are USD/year |
| `wwr` | We Work Remotely | eu | RSS, once per feed | feeds from config (`wwr_feeds`, default: management-and-finance, customer-support, product); title "Company: Title" split |

Per-source settings: `linkedin_location` (default "Lithuania"), `linkedin_eu_location` ("European Union"),
`linkedin_combine_keywords` (default 4: LinkedIn queries are grouped as `"a" OR "b" OR "c" OR "d"`, 0 = off).

Each source is enabled/disabled in Settings; a source runs only if its region is selected.

### 3.2 User's own portals ("custom sources")

The user can add any job site:

- **Fields:** name, search URL (`{kw}` marks where the search word goes; without `{kw}` the page is fetched once),
  optional link pattern (URL substring such as `/job/`), region (LT / EU remote), enabled flag.
- **Limits:** max 30 portals; name ≤40 chars (default = hostname); pattern ≤80; id = lowercase alphanumerics ≤12.
- **URL safety:** only `http`/`https`; reject `localhost`, `*.local`, private/loopback/link-local IPs (`BAD_URL`).
- **robots.txt:** checked for `*` before fetching; if disallowed, the portal can't be added / is skipped
  (status "blocked by the site's robots.txt"). A missing robots.txt means no restriction.
- **Test before add:** "Test" fetches the page with the user's first keyword (or "manager"), returns:
  found count, type (HTML/RSS), detected link pattern, up to 8 sample jobs (clickable). "Add" is allowed only after
  a successful test of the same URL. The detected pattern is filled into the form automatically.
- **Failure reasons shown:** robots-blocked; no jobs found (JS-only site, login, bot protection — suggest a pattern
  or RSS); loading error (message).
- Portals appear as separate rows ("★ name") in the Sources tab, not in the built-in sources list.
- Can be toggled on/off and deleted from the list.

**Automatic job-link detection** (HTML pages):
1. Collect all `<a>` links on the same site (ignore `www.`), excluding the page itself.
2. With a pattern: keep links whose URL contains it.
3. Without a pattern: drop links with text < 8 chars or navigation text (home, login, sign in, register, about,
   contact, privacy, cookies, terms, next, previous, more, search, menu, blog, faq, help, and Lithuanian
   equivalents: pradžia, prisijungti, registruotis, kontaktai, apie, daugiau, kitas, ankstesnis, paieška).
4. Group links by first path segment (`/jobs/`); score = count + "deep" links (path has 3+ digits or
   `word-word-word`) + 8 if the segment looks job-related (job, vacanc, vakans, darbas, darbo, skelbim, career,
   karjer, position, opening, offer, pasiulym, work, praca, stelle, ilmoitus, rabota, vakansij).
5. Best group needs ≥3 links, else "none found". Its segment becomes the pattern.
6. Title = first text chunk of the link; details = remaining chunks.

**RSS/Atom detection:** body starts with `<?xml` + `<rss`/`<feed`, or `<rss`/`<feed`. Items give title, link,
description (used as the full description, so no detail fetch is needed).

### 3.3 Listing parsing rules

- LinkedIn cards: job id from `/jobs/view/…(\d{6,})`; title, company, location, salary-info, `<time datetime>`.
  Canonical URL `https://www.linkedin.com/jobs/view/{num}/`.
- Other HTML portals: all anchors matching the site's link regex; URL without `#`/query; title = first text
  chunk, else words from the URL slug; keep the variant with the most text when the same job appears twice.
- Truncate: title 200, company 120, details 400, description 12 000 chars.
- Job ids for API/RSS/custom sources: numeric key, or the first 12 hex chars of MD5 of the key/URL.

### 3.4 Full description (detail page) parsing

1. LinkedIn: description block + job-criteria items; salary from a salary/compensation element or the text.
2. Others: **schema.org `JobPosting` JSON-LD** (also inside `@graph` and arrays): description, `baseSalary`
   (`minValue`/`maxValue`/`value`, `unitText` YEAR/HOUR/MONTH).
3. Fallback: page text without `nav/header/footer/aside/form`, scripts and styles.

---

## 4. Polite fetching (rate limiting) — must be preserved

| Rule | Default |
|---|---|
| One request at a time per host (hosts in parallel are fine, one worker per site) | — |
| Base pause between requests to the same host | 4 s |
| Per-host pauses | linkedin.com 12 s, remoteok.com 15 s, himalayas.app 6 s, jobicy.com 6 s |
| Jitter added to each pause | up to +40 % |
| On HTTP 429 / 503 / 999 | honour `Retry-After` (seconds or HTTP date); else wait 30 s, then 90 s |
| Max retries | 2 |
| Cooldown | if still failing, or `Retry-After` > 300 s → host paused for max(Retry-After, **6 h**), saved to `cooldown.json`, survives restarts |
| Cooled-down host | skipped for the rest of the scan; status "site asks to slow down (429), paused until DD.MM HH:MM" |
| Paging | `pages_per_keyword` = 2; stop when the page is empty, adds nothing new, or (setting on) has only already-known jobs |
| Detail pages per scan | `max_details` = 40 total; per site cap: linkedin 12, linkedin_eu 12; the rest is "queued" for the next scan |
| Description cache | jobs already in the DB with a description are never fetched again |
| Request headers | desktop browser User-Agent, `Accept-Language: lt,en;q=0.8` |
| Timeout | 25 s (robots.txt 15 s) |
| TLS | if certificate validation fails because of a missing CA store, fall back to the OS store / system tool |

Settings: `rate.interval_seconds`, `rate.per_host`, `rate.jitter`, `rate.max_retries`, `rate.cooldown_hours`,
`delay_seconds` (legacy), `stop_paging_when_no_new`.

---

## 5. Scan pipeline

Triggered by the **Scan** button, menu/tray, the daily schedule or the CLI. Only one scan at a time.

1. **Pre-check:** no search queries → error `NO_KEYWORDS` ("upload a CV or set queries in Settings"); UI jumps to
   Profile/CV.
2. Create a `runs` row (`running`), load cached descriptions and known job ids (`first_seen`), load cooldowns.
3. **① Collect listings** from all enabled sources in selected regions (parallel per site, serial per host).
4. **Apply stop words** (`exclude`) to title + company + details + URL.
5. **Reuse cached descriptions.**
6. **② Open full descriptions** for jobs without one, chosen by a quick title score > 0, highest first, up to the
   caps in §4. Quick title score = 3 if a target role is in the title, +1 role word, +1 domain word, +1 per
   keyword in the title.
7. **③ Analyse:** fit, salary, location, TOPSIS score, filters (§6).
8. Upsert all collected jobs into `jobs`, write all `results` rows, finish the run with `stats` and
   per-source status.
9. Write CSV + HTML report (§10). Send a system notification (§9).

**Progress shown live:** phase (①/②/③), elapsed time (min s), and the last 60 log lines (e.g.
`cvbankas «project manager» page 1: 12`, `📄 linkedin <title>`, `⏸ host: HTTP 429, waiting 30 s…`).

**Per-source status** saved with the run: found, requests, status (`ok` / paused message / robots), queued
detail pages.

**Run stats:** `raw`, `after_exclude`, `analyzed_full`, `cut_geo`, `cut_salary`, `cut_score`, `shown`, `new`,
`recent`.

**Errors** per source are collected (type + first 120 chars) and shown in the report; a failing source does not
stop the scan.

**Re-score without scanning** (`rescore`): takes the jobs of the last completed run, re-applies stop words and the
current profile/settings, no network, and saves it as a new run with `regions = "rescore"` and
`stats.rescore_of = <run id>`. Refused while a scan is running. Needs at least one completed scan.

---

## 6. Scoring and ranking

### 6.1 Text matching

- Normalise: Unicode NFKD, remove diacritics, lowercase (so `vadovė` matches `vadov`).
- Term match = from the start of a word; terms of ≤3 chars must match a whole word (`sla` ≠ `slack`).
  CV parsing additionally requires that the term is not preceded by a letter, `+`, `#` or `.`.

### 6.2 Fit (0–1)

`fit = 0.40·role + 0.35·skills + 0.10·language + 0.15·seniority − penalties`, clamped to 0–1
(weights configurable in `profile.fit_weights`).

- **Role** (title + URL slug words): 1.0 if any `target_roles` match; else 0.6 if a role word *and* a domain word
  (`it_words`) match, 0.3 role word only, 0.2 domain word only, 0.
  Default role words: manager, lead, head, vadov, director, owner, coordinator.
- **Skills:** group coverage = matched skill groups / `skill_groups_for_full` (cap 1). If the user has custom
  skills: custom coverage = matched custom skills / min(count, `custom_skills_for_full` = 5);
  skills = average of both (or custom only if there are no groups). Keep up to 4 hit terms per matched group.
- **Language:** 0 if the job requires a penalty language (patterns like "fluent/native/advanced/proficient/
  excellent/good/business/working … <lang>" or "<lang> speaking/language/kalb/speaker/required") → flag
  "language required: X"; 1.0 if a bonus language appears; else 0.5.
- **Seniority** (title): 1.0 if a "good" word; 0.4 if a "low" word (flag "below your level"); else 0.6.
- **Red flags** (title): each matching category subtracts `red_flag_penalty` (0.4) unless the role matched 1.0.
  Defaults: "developer role (coding)" (developer, programuotoj, software engineer, devops engineer, data engineer,
  qa engineer, tester, frontend, backend, full stack, architect); "sales" (sales, account executive, pardavim,
  business development).
- Flag "title-only analysis" when there is no description.
- Output per job: fit, role/skills/language/seniority components, matched groups (with terms), missing groups,
  matched custom skills, flags.

### 6.3 Salary

- **Parse** from text: `4 200 - 5 500 €`, `€4,000 - €5,500`, `Nuo 2500 EUR`, thousands with `.`/`,`/spaces,
  decimals dropped. Context (±80 chars) decides:
  - **net** if it mentions "atskaičius", "į rankas", "neto", "net", "after tax" (but not "neatskaičius");
  - **period**: year (`/yr`, `/year`, "per year", "metin"), hour (`/h`, `/val`, "per hour", "valand"), else month.
- From APIs: min/max, period, currency (default USD); period guessed as year if > 15 000.
- **Convert to monthly gross EUR:** currency via `fx_to_eur` (EUR 1, USD 0.86, GBP 1.15, CHF 1.07, PLN 0.235,
  SEK 0.09, NOK 0.085, DKK 0.134, CZK 0.04, CAD 0.62; unknown currency → no salary); year ÷12, hour ×168;
  "monthly" > 15 000 treated as yearly; net × `net_to_gross` (1.65); accept only 300–60 000 €/month.
- **Filter:** hide if `hi < min` or `lo > max` (0 = no limit) → "salary out of range".
- **Salary score:** `(mid − min) / (target − min)` clamped 0–1 (1.0 if target ≤ min).
  No salary: hide ("salary not stated") if `include_unknown` is off, else score `unknown_score` (0.5).
- UI marks net-converted salaries with "≈".

### 6.4 Location

- **LT jobs:** 1.0 if any location stem appears in title/details/first 3 000 chars of description/URL (defaults:
  nuotol, remote, hybrid, hibrid, lithuania, lietuv; plus the CV city stem), else 0.
- **EU remote jobs — eligibility from Lithuania:** empty/"?"/"remote" 0.6; Lithuania/Lietuva/Baltic 1.0;
  Europe/EMEA/EEA/EU 1.0; worldwide/anywhere/global 0.8; CET/CEST/EET/EEST or UTC/GMT+0…+3 0.8; anything else =
  not eligible → hidden ("remote only for: …") when `strict_eu_eligibility` is on, else score 0.2.

### 6.5 AHP + TOPSIS

- Criteria: fit, salary, location. Default Saaty matrix `[[1,2,4],[1/2,1,2],[1/4,1/2,1]]` → weights
  57.1 % / 28.6 % / 14.3 %.
- AHP: geometric-mean weights, λmax, CI = (λ−n)/(n−1), CR = CI/RI (RI: n=3 0.58, 4 0.90, 5 1.12, 6 1.24, 7 1.32,
  8 1.41); CR < 0.10 = consistent (shown in the report).
- TOPSIS with **absolute** reference points: ideal = 1, anti-ideal = 0 on every criterion, so scores are
  comparable between scans: `score = d⁻ / (d⁺ + d⁻)`, weighted Euclidean distances. 1.00 = ideal job.
- **Shown** if `score ≥ min_score` (0.5) **and** `fit ≥ min_fit` (0.4); otherwise "below threshold".
- Sort by score, descending.

### 6.6 New vs history

- `is_new` = job id never seen before this run.
- `recent` = first seen within `new_window_hours` (24) — used in the report's "New" section.
- UI Results tab: **New** = shown jobs with `is_new`; **History** = shown jobs seen in earlier scans.

---

## 7. CV upload and profile building

### 7.1 Upload

- Formats: **PDF, DOCX, DOC, RTF, ODT, TXT, MD**; max 10 MB; only the latest CV is kept (`cv/cv.<ext>`).
- Ways to upload: drag & drop onto the drop zone; "Choose file…" (native file dialog, fallback to a file input).
- Rejected: unsupported extension, empty, > 10 MB, or < 200 chars of text ("scanned image?").
- Privacy note in UI: "Your CV is processed and stored only on this computer — it is never sent anywhere."
- **[NEW]** Text extraction must work on all three OSes for PDF, DOCX, ODT, RTF and TXT (today PDF/RTF/ODT/DOC
  rely on macOS tools). DOC (binary Word) **[DECIDE]** support or reject with a clear message.
  **[DECIDE / optional]** OCR for scanned PDFs.

### 7.2 Parsing (rule-based, offline)

From the CV text extract:

- **Job titles** (max 12): phrases of up to 4 capitalised words ending in a role noun (Manager, Lead, Leader, Head,
  Director, Engineer, Developer, Analyst, Consultant, Specialist, Coordinator, Administrator, Officer, Architect,
  Designer, Accountant, Agent, Owner, Scientist, Tester, Assistant, Representative, Advisor/Adviser, Executive,
  Supervisor, Programmer, Recruiter, Controller, Auditor, plus Lithuanian forms: vadovas/vadovė, specialistas/ė,
  vadybininkas/ė, inžinierius/ė, programuotojas/a, analitikas/ė, konsultantas/ė, direktorius/ė), from lines ≤160
  chars; plus "Chief … Officer", COO, CTO, CIO.
- **Skills** by 15 groups (taxonomy below); per group the list of matched terms.
- **Languages** (16: English, Lithuanian, Russian, Norwegian, Swedish, Danish, Finnish, German, French, Polish,
  Spanish, Italian, Dutch, Latvian, Estonian, Ukrainian; EN + LT + native names). A language followed within 30
  chars by limited/basic/elementary/beginner/A1/A2/pradin/bazin → "basic level" list.
- **Years of experience:** from year ranges (`2018 – present`, `Jan 2015 - Mar 2019`, "dabar", "nuo", …):
  current year − earliest start year (1970…now).
- **Seniority:** senior if any title is a lead title (manager, lead, head, director, chief, officer, vadov,
  direktor, owner, supervisor) or ≥ 5 years.
- **City:** Vilnius, Kaunas, Klaipėda, Šiauliai, Panevėžys, Alytus, Marijampolė, Utena, Riga, Tallinn, Warsaw.
- **Search queries** (max 7): from titles (senior + lead titles → only lead titles), each reduced to its 2 last
  meaningful words ("User Support Team Manager" → "support manager"; C-level → "operations manager"/"head of it"/
  "general manager"); up to 4; plus queries from the 3 strongest skill groups (senior / non-senior variant, e.g.
  Project management → "project manager" / "project coordinator"); plus Nordic languages as queries (niche market).

Skill taxonomy (group → example terms; EN + Lithuanian stems):
Project management, Agile/Scrum, ITSM/Support, Delivery/Operations, Cloud/Infrastructure, Software development,
Data/Analytics, Tools, People management, Finance/Banking, Sales/Customer, Marketing, Logistics, Design/UX, HR.
(Copy the full term lists from `src/cvparse.py` `TAXONOMY` and the group→query map `GROUP_QUERY`.)

### 7.3 Profile patch built from the CV

- `keywords` = queries; `profile.target_roles` (≤20) = queries + normalised titles + their reduced forms.
- `profile.skill_groups` = matched groups with full taxonomy terms; `skill_groups_for_full` =
  clamp(round(n·0.6), 2, 4).
- `profile.it_words` (domain words, ≤15) = "it" + non-generic words from titles.
- Red flags: remove "developer" if the CV is a developer/engineer/architect or has ≥4 software skills; remove
  "sales" if titles include sales/account/business development.
- Seniority words: senior → good: manager, lead, head, senior, vadov, director, owner, principal, vyr;
  low: specialist, agent, assistant, operator, konsultant, representative, advisor, trainee.
  Non-senior → good: junior, jaunesn, specialist, assistant, trainee, associate, analyst; low: head of, director,
  chief, principal.
- Language bonus = stems of the user's non-common languages (+ scandinav, nordic if Nordic); penalty = all pool
  languages the user does not know (Nordic languages count as mutually understood).
- `locations` = city stems + default remote/hybrid/LT stems.
- `exclude` = junior, jaunesn, internship, praktik for senior profiles.

### 7.4 Review, apply, restore

- After upload the UI shows (editable before applying): file name + date, applied status, job titles (chips),
  search queries (editable field), skill groups with terms (checkboxes, all on, sorted by number of hits),
  "My skills & abilities" (pre-filled with CV skill terms, ≤30, if the user has none), languages (with "basic
  level"), experience years, search level (senior/management vs entry/mid), city.
- **Apply profile:** saves the current settings to `config.backup.json` (or an empty one), writes the patch with
  the user's edits (queries, ticked groups, skills; groups-for-full = clamp(round(n·0.6), 1, 4)), marks applied.
- **Restore previous profile:** puts the backup back, deletes it, marks the CV not applied.
- After applying: hint "Re-score (instant, existing jobs) or Scan (new search)"; buttons Re-score / Restore.
- Empty profile (no queries): Results tab shows "Your search profile is empty. Upload your CV…" + button.

---

## 8. Settings (editable in the UI)

| Setting | Key | Default | UI control / rules |
|---|---|---|---|
| Interface language | `ui_lang` | `en` | EN/LT/RU buttons in the header + menu; only en/lt/ru accepted |
| Regions | `regions` | `["lt","eu"]` | checkboxes "🇱🇹 Lithuania — all formats", "🌍 Europe — remote"; at least one required |
| Search queries | `keywords` | `[]` | text area with quote parsing (§8.1), max 25, each ≤60 chars, case-insensitive dedupe |
| Skills & abilities | `profile.custom_skills` | `[]` | same parser, max 60 |
| Stop words | `exclude` | `[]` | comma-separated |
| Score threshold | `min_score` | 0.5 | number 0–1, step 0.05 |
| Fit threshold | `min_fit` | 0.4 | number 0–1, step 0.05 |
| Salary min / target / max | `salary.min/target/max` | 0 / 3000 / 0 | € gross per month, 0 = no limit; target forced ≥ min |
| No salary stated | `salary.include_unknown` | show | show / hide |
| "New" window | `new_window_hours` | 24 | (not in UI form today) |
| Strict remote eligibility | `strict_eu_eligibility` | on | checkbox |
| Sources | `sites` | all 10 | checkbox per built-in source with LT/EU tag |
| Own portals | `custom_sources` | `[]` | separate section (§3.2) |
| Daily scan | (OS scheduler) | off | checkbox + time (HH:MM) + Apply (§9) |

Advanced (config file only): `locations`, `linkedin_location`, `linkedin_eu_location`, `wwr_feeds`, `fx_to_eur`,
`pages_per_keyword`, `max_details`, `max_details_per_site`, `rate.*`, `linkedin_combine_keywords`,
`stop_paging_when_no_new`, `salary.unknown_score`, `salary.net_to_gross`, `criteria`, `ahp_matrix`, all of
`profile.*`. Dictionary keys `skill_groups`, `title_red_flags`, `max_details_per_site` replace the default
instead of merging.
**[NEW, optional]** An "Advanced" settings page for AHP matrix, fit weights, rates (with limits that never go below
the polite defaults), FX rates.

After saving: "✅ Saved — applies from the next scan" and a "Re-score found jobs" button (if a scan exists).

### 8.1 Query / skill input parser

- Separators: whitespace, `,`, `;`. Quoted phrases (`"…"`, `“…”`, `„…“`, `«…»`, `‟…”`) are one item.
- Collapse spaces, dedupe case-insensitively, truncate items to 60 chars, cap at max.
- Live preview under the field: "Recognized queries: N" + chips; warnings for unclosed quote and over-max; note:
  "Each query is a separate search on every site: the more queries, the longer the scan" (skills: "Skills don't
  make the scan longer").
- Display back: multi-word items in quotes.

---

## 9. Daily scheduled scan and notifications

- **Daily scan** at a user-chosen time, runs **without the window** (headless scan, results go to the same DB,
  report written, notification sent). Status in Settings: "✅ Every day at HH:MM" / "Off".
- Per-OS implementation **[NEW for Win/Linux]**:
  - macOS: LaunchAgent (`~/Library/LaunchAgents/<id>.plist`, `StartCalendarInterval`).
  - Windows: Task Scheduler (`schtasks /Create /SC DAILY /ST HH:MM …`, query, delete).
  - Linux: systemd user timer (`~/.config/systemd/user/*.timer` + `.service`), fallback cron.
- **Self-repair:** if the app was moved/renamed/updated, re-register the schedule with the new path at startup.
- **Notification** after each scan: title "LT_Job_Scanner", text by language:
  EN "{shown} matching jobs, {new} new" · LT "Tinkamų skelbimų: {shown}, naujų: {new}" ·
  RU "{shown} подходящих вакансий, новых: {new}". Native notifications on all three OSes.
  **[NEW, optional]** clicking the notification opens the app on Results.

---

## 10. Reports (export)

After each scan:

- **CSV** (`UTF-8 with BOM`, for Excel): all collected jobs sorted by score: shown, score, fit, new, site, title,
  company, salary_gross_month, matched, missing, flags, hidden_reason, url.
- **HTML report** (standalone, `latest.html` + dated copy): funnel (collected → after stop words → full text
  analysed → remote not available → salary filtered → below threshold → shown: new / history), filter summary,
  regions, AHP weights + CR, fit formula, "New" table and collapsible "History" table (score bar, fit components,
  matched/missing/flags tags, salary), per-source table (found, requests, status, queued) and up to 15 unique
  errors.
- UI buttons open the data folder, the latest HTML report and the config file in the OS default apps.
- **[NEW, optional]** "Export" button in Results (CSV/JSON of the current view).

---

## 11. User interface

Single main window; header + stats + tabs. Light and **dark mode** (follows the OS). Toast messages (bottom right,
6 s).

### 11.1 Header

App name + subtitle ("job search: Lithuania + remote in Europe"), "Last scan: <date>" / "No scans yet",
language buttons EN/LT/RU, primary **🔎 Scan** button (shows "⏳ Scanning…" and is disabled while scanning).

### 11.2 Stats cards and chart (above tabs)

Cards: matches in last scan, new in last scan, jobs collected, matches all time (distinct jobs ever shown), jobs in
database, scans total. Bar chart of the last 20 completed scans: shown (light) with new (dark) overlaid, date label,
tooltip "date: matches N, new M". Empty state text before the first scan.

### 11.3 Scan progress panel

Visible while scanning: spinner, phase text, elapsed time, live log. Polls every 1.5 s while scanning, 10 s
otherwise. When a scan ends: reload data, switch to Results, toast on error.

### 11.4 Tabs

1. **Results** — latest completed run. Filter box (title, company, site, geo). "Scan <date> · sorted by best match".
   Section **🆕 New** (not in history) and **🕘 History** (seen earlier), each with counts and empty states.
2. **Full history** — every job that ever passed the filter, its latest shown result, sorted by score; extra info
   "matched in N scan(s)" and "present / not found in last scan".
3. **Scans** — table of the last 30 runs: #, start, end, regions, collected, analysed, salary filtered, below
   threshold, matches, new, status (✅ / ⏳ / ⛔ interrupted).
4. **Sources** — per-source status of the last run: name (★ for own portals), found, requests, status (✅ ok / ⏸
   message), queued detail pages; explanation of gentle mode.
5. **Profile / CV** — §7.
6. **Settings** — §8, own portals §3.2, daily scan §9, files (data folder / HTML report / config + data path),
   **Danger zone** (§13).

**Job card:** score (2 decimals) with bar and "fit 0.xx"; clickable title (opens the posting in the default
browser) + NEW badge; company · region (🇱🇹 LT / 🌍 EU remote) · site · geo/details; first seen · last seen;
role / skills / language / level components; tags: ✓ matched groups (tooltip with terms), ✗ missing groups,
⚠ flags; "★ your skills" tags for matched custom skills; salary "lo–hi" (≈ if from net) in "€/month gross".

### 11.5 Menus and shortcuts

| Menu | Items (shortcut, macOS ⌘ / others Ctrl) |
|---|---|
| App | About · Settings… (,) · Hide (H) · Quit (Q) |
| Edit | Undo, Cut, Copy, Paste, Select All |
| Scan | Scan now (S) · Add job portal… (P; opens Settings and focuses the portal URL) · Daily scan… |
| View | Results (1) · Full history (2) · Scans (3) · Sources (4) · Settings (5) · Profile/CV (6) · Refresh data (R) · Reload window (Shift+R) |
| Language | English · Lietuvių · Русский (menu is rebuilt in the new language) |
| Files | Open data folder · Open HTML report · Open config.json |

Every menu action must also be reachable from the window itself (no menu-only features).

### 11.6 i18n

- All visible strings in EN / LT / RU; English default and fallback. Translate the ~190 UI keys from
  `src/ui.html` (`I18N`), menu strings from `src/window.js` (`MT`), notification texts.
- Skill group names, flags and pause statuses are stored in English (older data in Russian) and translated when
  shown; keep the legacy Russian → key mapping for imported data.
- Language change is saved to settings immediately and applied without restart.
- Reset-dialog and hint texts must be platform-neutral (today they mention "Mac" / "macOS Notification Center").

### 11.7 Accessibility **[NEW]**

Keyboard navigation for all controls, visible focus, screen-reader labels, sufficient contrast in both themes.

---

## 12. Command line / headless

- `scan` without UI (`--no-open` = do not open the report) — used by the schedule.
- `--get <dotted.path>` prints a setting (JSON for non-strings); `--set path=value` (value parsed as JSON, else
  string; can repeat).
- Data-folder override via environment variable.

---

## 13. Delete all data (full reset)

- Settings → Danger zone → **🗑 Delete all data** → modal listing what will be deleted (scans, results, history; CV
  and profile; preferences; daily schedule; logs, reports, window cache, site pauses), "This cannot be undone",
  type the localised word (**DELETE** / lt / ru equivalent) to enable **Delete permanently**.
- Refused while a scan is running.
- Deletes: scheduled task, every file in the data folder, the window/web-view cache and storage, saved window
  position, old-version data folders, in-memory state (log, site status, seen set, cooldowns).
- **Verifies** and reports: remaining files, schedule removed, cache leftovers → "✅ All data deleted and verified"
  or "⚠ Deleted, but these remain: …".
- Leaves an empty data folder; the app returns to the neutral default profile.
- Anything new the rewrite stores (WebView profile, registry keys, tray settings, logs, keychain items…) must be
  added to this reset and its verification.

---

## 14. Security and privacy requirements

- No remote backend. If the new stack uses a local server between UI and core, it binds to `127.0.0.1` only, on
  a random port, with a random per-launch token checked on **every** request (today: `X-Token` header or `?t=`).
  With an in-process IPC stack (e.g. Tauri commands / Electron IPC) apply the same "only our UI can call it" rule.
- Opening things from the UI: only `http(s)` URLs, or files inside the data folder (folder, latest report, config).
- Custom portal URLs: SSRF guard (§3.2) + robots.txt.
- All rendered text from job sites is HTML-escaped; no remote scripts in the UI; strict CSP **[NEW]**.
- Uploads capped at 10 MB (request body cap 15 MB).
- No cookies/logins to job sites; LinkedIn uses only public guest pages and can be disabled.
- Text files read/written as UTF-8 on every OS; logs must not crash on non-ASCII characters (emoji in log lines).

---

## 15. Tests to carry over (offline)

Port these as unit tests in the new stack (fixtures from `tests/test_core.py`):

- Salary parsing: `"4 200 - 5 500 €/mėn."` → 4200–5500; `"€4,000 - €5,500"`; `"Nuo 2500 EUR"` → 2500; no salary →
  none; `"2000 - 2600 € į rankas"` → net, gross > 2000; 60 000–72 000 EUR/year → 5000–6000/month.
- AHP default matrix: weights sum to 1, CR < 0.10. TOPSIS: [1,1,1] → 1.0, [0,0,0] → 0.0.
- Link auto-detection on a sample page → pattern `/jobs/`, first titles "IT Project Manager", "Service Desk Team
  Lead". RSS detection and parsing.
- EU eligibility: Europe 1.0, Lithuania 1.0, Worldwide 0.8, United States → not eligible.
- Custom skills raise fit; 4 custom hits found.
- CV parsing of the sample CV: title "IT Project Manager", query "project manager", senior, German = basic, city
  Vilnius, no junior roles in target roles.

New tests **[NEW]**: data-folder resolution per OS, scheduler command building per OS, CV text extraction for
each format, reset completeness, rate limiter (pause/jitter/back-off/cooldown) with a fake clock, query parser.

---

## 16. Known limitations (current app) and improvement ideas

Limitations to keep in mind:
- Portals change HTML; parsers break silently → Sources tab shows status. **[NEW]** per-source "last success"
  date and a warning when a source returns 0 results several scans in a row.
- JS-only / login / bot-protected sites are not supported for custom portals.
- CV parsing and matching are keyword-based, not semantic.

Optional ideas for the rewrite (not required for parity):
- Mark jobs as *applied / hidden / favourite* with notes.
- Job detail side panel with the cached description and highlighted matched terms.
- Per-job "why hidden" view for filtered-out jobs (data already stored in `results.drop_reason`).
- Configurable search regions beyond Lithuania (country/city presets).
- Import/export of settings and portals.
- **[DECIDE]** Optional semantic matching (local embeddings) — must stay offline and private.

---

## 17. Reference: where things live in the current code

| Topic | File / symbol |
|---|---|
| Sources, URLs, link regexes | `src/jobscan.py` `SITES`, `API`, `api_*` |
| Defaults | `src/jobscan.py` `DEFAULT_CONFIG`, `REPLACE_WHOLE` |
| Rate limiting | `fetch`, `retry_after_seconds`, `host_interval`, `cooldown.json` |
| Parsing | `parse_linkedin`, `parse_listing`, `parse_detail`, `detect_job_links`, `parse_feed` |
| Scoring | `analyze`, `parse_salary`, `to_monthly_gross`, `eu_eligibility`, `ahp_weights`, `topsis_abs`, `evaluate` |
| Pipeline | `run`, `rescore`, `save_results`, `report` |
| CV | `src/cvparse.py` `extract_text`, `parse_cv`, `build_profile_patch`, `TAXONOMY`, `LANGS`, `GROUP_QUERY` |
| API / reset / schedule / portals | `src/server.py` |
| UI, i18n | `src/ui.html` (`I18N`, tab renderers) |
| Native menus | `src/window.js` (`MT`, `buildMenu`, `buildStatusItem`) |
| Architecture & platform notes | `docs/ARCHITECTURE.md` |
