## 15. Required tests (offline)

Unit tests (fixtures are written for this project):

- Salary parsing: `"4 200 - 5 500 €/mėn."` → 4200–5500; `"€4,000 - €5,500"`; `"Nuo 2500 EUR"` → 2500; no salary →
  none; `"2000 - 2600 € į rankas"` → net, gross > 2000; 60 000–72 000 EUR/year → 5000–6000/month.
- AHP default matrix: weights sum to 1, CR < 0.10. TOPSIS: [1,1,1] → 1.0, [0,0,0] → 0.0.
- Link auto-detection on a sample page → pattern `/jobs/`, first titles "IT Project Manager", "Service Desk Team
  Lead". RSS detection and parsing.
- EU eligibility: Europe 1.0, Lithuania 1.0, Worldwide 0.8, United States → not eligible.
- Custom skills raise fit; 4 custom hits found.
- CV parsing of the sample CV: title "IT Project Manager", query "project manager", senior, German = basic, city
  Vilnius, no junior roles in target roles.

Also: data-folder resolution per OS, scheduler command building per OS, CV text extraction for
each format, reset completeness, rate limiter (pause/jitter/back-off/cooldown) with a fake clock, query parser.
