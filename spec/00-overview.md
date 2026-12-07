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
