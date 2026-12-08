# Fixtures

Saved copies of real job-site pages, used by the parser tests (offline, same result every run).

- Captured once with `cargo run -p jf-sources --example capture -- all` → `fixtures/raw/` (gitignored, never committed).
- Cleaned with `cargo run -p jf-sources --example anonymise` → `fixtures/<site>/`: scripts, styles, forms and
  page-state data removed, lists cut to 10 jobs, e-mails → `contactN@example.com`, phones → `+370 600 00000`,
  names from contact fields → `Vardas Pavardė`.
- After re-capturing, check the output by hand for names that appear only in prose before committing.
- `meta.json` in each folder records the URLs, statuses and capture time.
- `portal/` and `cv/` are hand-written (fictional). `cv/sample.txt` is the source; the other CV formats were made
  from it with macOS `textutil -convert <fmt>` and `cupsfilter` (PDF).
