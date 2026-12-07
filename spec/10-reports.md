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
- (optional) "Export" button in Results (CSV/JSON of the current view).
