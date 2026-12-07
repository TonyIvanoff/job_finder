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
