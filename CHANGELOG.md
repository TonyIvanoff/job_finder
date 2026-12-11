# Changelog

All notable user-visible changes to this project are documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/); the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- **Favourites**: mark any job ad with ☆ to keep it in the new **Favourites** tab (⌘7 / Ctrl+7).
- **Applied** / **Rejected** buttons on every job ad, for your own record; the counts show in the stats cards
  next to favourites.
- **Apply ↗** button on every job ad: opens the ad's own application / "send CV" page when the site names
  one, otherwise the ad itself.
- **Skip ads older than N days** (Settings, default 30; 0 = no limit): old job ads are no longer opened,
  analysed or saved, so scans spend no time on them. The Scans table shows how many were skipped.
- **Archive**: job ads first seen more than 90 days ago move from Full history to the new **Archive** tab
  (⌘8 / Ctrl+8) automatically; favourites are never archived. **Clear archive** deletes them for good after
  you confirm.

### Changed

- Scans are faster: at most 4 LinkedIn job pages (and 4 LinkedIn EU) are opened per scan instead of 12 each.
  LinkedIn slows the app down with long waits when it opens many; the remaining LinkedIn ads get opened
  in later scans.

- **Results** now shows only the job ads that are new in the latest scan. When there are none, it says so
  and offers a button to the full history.
- **Full history** is divided by scan date, newest scan on top: each job is listed under the scan that
  first found it.
- The **Edit** menu (Undo, Redo, Cut, Copy, Paste, Select All) now follows the interface language.

### Added

- **Interface scale** slider in a bar at the top of the window: 85 % to 125 % (default 100 %). Text, tables
  and buttons all grow or shrink (the bar itself keeps its size); the choice is remembered.

### Security

- The window may now only listen for app events and open the file picker; everything else goes through
  the app's own checked commands.
- Updated the DOCX reader (zip) and the built-in SQLite to versions with published security fixes.

### Added

- Long lists show 100 jobs at a time with a **Show more** button; Full history's filter stays visible.
- Faster statistics and Full history with large data (database index, upgraded automatically).

- Only the tab content scrolls: the header, statistics, tabs and the Results filter / export bar stay in
  place.

- Project skeleton (Phase 0): Cargo workspace with `jf-core`, `jf-cv`, `jf-net`, `jf-sources`, `jf-store`,
  `jf-engine`, `jf-platform` and the `src-tauri` app shell (binary `jobfinder`); Svelte 5 + TypeScript
  frontend under `ui/`; shared `i18n/` tables (en/lt/ru) with loaders for Rust and the UI; app constants
  module; CI workflow for macOS (arm64 + x64), Windows and Linux.
- First working slice (Mac): press **Scan** to search cvbankas.lt and Remote OK with the queries in
  `config.json`; live progress, results list (title, company, salary, score, link, "new" badge) in
  English, Lithuanian and Russian. The window can't be closed while a scan runs; the scan finishes and saves.
- All ten built-in sources now scan: LinkedIn (Lithuania and remote EU), cvbankas.lt, cvonline.lt, cvmarket.lt,
  cv.lt, Jobicy, Himalayas, Remote OK and We Work Remotely.
- Own job portals listed in `config.json` (`custom_sources`) are scanned too: job links are found automatically
  (or by a link pattern), RSS/Atom feeds are read, and each site's robots.txt is respected.
- Scans open full job descriptions for the most promising jobs (up to 40 per scan; the rest next time).
  Lithuanian queries are searched in English on EU boards and LinkedIn.
- Each scan writes a report to the `reports` folder: a CSV of all collected jobs (opens in Excel) and an HTML
  page with the funnel, filters, ranking weights, new and earlier jobs, sources and errors (`latest.html`).
- Command line: `jobfinder scan [--no-open]` runs a scan without the window; `--get <setting>` and
  `--set <setting>=<value>` read and change settings. Logs are kept in the `logs` folder.
- Accessibility: skip link, screen-reader names for languages, tags and scores, announced messages, focus kept
  in and returned from the delete dialog, reduced motion respected.
- Results can be exported as CSV or JSON.
- macOS app and disk image (`.dmg`, about 7 MB), for Apple Silicon and Intel, published with SHA-256
  checksums; README explains how to open the unsigned app.
- Job cards no longer show the euro sign twice or repeat the location.
- An uploaded CV that is not applied yet is now flagged in Results and at the top of Profile / CV, with an
  Apply button there.
- All tabs: Results (filter, New / History, full job cards), Full history, Scans, Sources (own portals ★,
  warning after 3 scans with 0 results), Profile / CV (drop or choose a file, edit and apply, restore),
  Settings (search, salary, sources, own portals with test, daily scan, files, delete all data).
- New window layout: header with last scan date and EN/LT/RU buttons, six statistics cards, a chart of the
  last 20 scans (also as a table), a progress panel with live log, tabs, and messages in the corner; light
  and dark mode follow the system.
- Menus (App, Edit, Scan, View, Language, Files) and a tray icon, in the interface language; a notification
  after each scan; the window remembers its position; opening the app twice focuses the open window; the
  daily scan runs in the open window if there is one, otherwise in the background.
- Scan progress shows the elapsed time, and a scan started elsewhere (background run) shows its phase and log.