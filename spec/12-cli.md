## 12. Command line / headless

- `scan` without UI (`--no-open` = do not open the report) — used by the schedule.
- `--get <dotted.path>` prints a setting (JSON for non-strings); `--set path=value` (value parsed as JSON, else
  string; can repeat).
- Data-folder override via environment variable.
