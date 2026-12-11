## 3. Job sources

### 3.1 Built-in sources

Region `lt` = Lithuania (any work format). Region `eu` = remote, open to EU/Lithuania.

| Key | Site | Region | Type | How |
|---|---|---|---|---|
| `linkedin` | LinkedIn (public guest search, no login) | lt | HTML | `https://www.linkedin.com/jobs-guest/jobs/api/seeMoreJobPostings/search?keywords={kw}&location={loc}&f_TPR=r604800&start={offset}`, step 10; detail page `…/jobs-guest/jobs/api/jobPosting/{num}` |
| `cvbankas` | cvbankas.lt | lt | HTML | `https://www.cvbankas.lt/?keyw={kw}&page={page}`; link `^https?://(www.)?cvbankas.lt/<slug>/(\d+-\d+)/?$` |
| `cvonline` | cvonline.lt | lt | HTML | `https://www.cvonline.lt/lt/search?keywords%5B0%5D={kw}&offset={offset}`, step 20; jobs from the page's `__NEXT_DATA__` JSON (`props.pageProps.searchResults.vacancies[]`: `id`, `positionTitle`, `employerName`, `salaryFrom`/`salaryTo`, `publishDate`, `remoteWork`); detail `https://www.cvonline.lt/lt/vacancy/{id}` |
| `cvmarket` | cvmarket.lt | lt | HTML | `https://www.cvmarket.lt/joboffers.php?keyword={kw}&start={offset}`, step 25; link `<slug>-(\d{6,})` |
| `cvlt` | cv.lt | lt | HTML | `https://www.cv.lt/jobs?keyword={kw}&start={offset}`, step 25; link `<slug>-(\d{7,})` |
| `linkedin_eu` | LinkedIn, location "European Union" + Remote filter (`f_WT=2`) | eu | HTML | as `linkedin` |
| `jobicy` | Jobicy | eu | JSON API, per keyword | `https://jobicy.com/api/v2/remote-jobs?count=50&geo=europe&tag={kw}` |
| `himalayas` | Himalayas | eu | JSON API, per keyword | `https://himalayas.app/jobs/api/search?q={kw}`; geo from `locationRestrictions` or "Worldwide (UTC±…)" from timezone restrictions; description comes with the API (job pages are bot-protected, never fetched) |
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
4. **Apply link** (D63): APIs that name one (Remote OK `apply_url`, Himalayas `applicationLink`); on detail
   pages LinkedIn's hidden offsite `applyUrl`, else the first link with a short text containing an apply /
   send-CV phrase (EN "apply", LT "kandidatuoti", "siųsti CV", "pateikti CV", RU "откликнуться"), skipping
   `#` anchors and sign-up / login / auto-apply links. Resolved against the page URL, http(s) only, ≤2 000
   chars, query kept. Stored in `jobs.apply_url` (a newer link replaces it).
