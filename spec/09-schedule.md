## 9. Daily scheduled scan and notifications

- **Daily scan** at a user-chosen time, runs **without the window** (headless scan, results go to the same DB,
  report written, notification sent). Status in Settings: "✅ Every day at HH:MM" / "Off".
- Per-OS implementation:
  - macOS: LaunchAgent (`~/Library/LaunchAgents/<id>.plist`, `StartCalendarInterval`).
  - Windows: Task Scheduler (`schtasks /Create /SC DAILY /ST HH:MM …`, query, delete).
  - Linux: systemd user timer (`~/.config/systemd/user/*.timer` + `.service`), fallback cron.
- **Self-repair:** if the app was moved/renamed/updated, re-register the schedule with the new path at startup.
- **Notification** after each scan: title "JobFinder", text by language:
  EN "{shown} matching jobs, {new} new" · LT "Tinkamų skelbimų: {shown}, naujų: {new}" ·
  RU "{shown} подходящих вакансий, новых: {new}". Native notifications on all three OSes.
  (optional) clicking the notification opens the app on Results.
