## 5. Scan pipeline

Triggered by the **Scan** button, menu/tray, the daily schedule or the CLI. Only one scan at a time.

1. **Pre-check:** no search queries → error `NO_KEYWORDS` ("upload a CV or set queries in Settings"); UI jumps to
   Profile/CV.
2. Create a `runs` row (`running`), load cached descriptions and known job ids (`first_seen`), load cooldowns.
3. **① Collect listings** from all enabled sources in selected regions (parallel per site, serial per host).
4. **Apply stop words** (`exclude`) to title + company + details + URL, and the **age limit** (D64): ads posted
   more than `max_age_days` ago are dropped here — not opened, analysed or stored (`stats.cut_age`, log
   `⏭ skipped N job ads older than D days`). Age = the source's posting date (APIs/RSS, LinkedIn `<time>`,
   cvonline `publishDate`), else "prieš N val./d./sav./mėn." or a lone `YYYY-MM-DD` in the details; unknown
   age → kept.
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
