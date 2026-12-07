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
