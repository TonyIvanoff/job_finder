## 14. Security and privacy requirements

- No remote backend and no local HTTP server: UI ↔ core only via Tauri IPC, callable only by our main window.
- Opening things from the UI: only `http(s)` URLs, or files inside the data folder (folder, latest report, config).
- Custom portal URLs: SSRF guard (§3.2) + robots.txt.
- All rendered text from job sites is HTML-escaped; no remote scripts in the UI; strict CSP.
- Uploads capped at 10 MB (request body cap 15 MB).
- No cookies/logins to job sites; LinkedIn uses only public guest pages and can be disabled.
- Text files read/written as UTF-8 on every OS; logs must not crash on non-ASCII characters (emoji in log lines).
