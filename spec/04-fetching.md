## 4. Polite fetching (rate limiting) — must be preserved

| Rule | Default |
|---|---|
| One request at a time per host (hosts in parallel are fine, one worker per site) | — |
| Base pause between requests to the same host | 4 s |
| Per-host pauses | linkedin.com 12 s, remoteok.com 15 s, himalayas.app 6 s, jobicy.com 6 s |
| Jitter added to each pause | up to +40 % |
| On HTTP 429 / 503 / 999 | honour `Retry-After` (seconds or HTTP date); else wait 30 s, then 90 s |
| Max retries | 2 |
| Cooldown | if still failing, or `Retry-After` > 300 s → host paused for max(Retry-After, **6 h**), saved to `cooldown.json`, survives restarts |
| Cooled-down host | skipped for the rest of the scan; status "site asks to slow down (429), paused until DD.MM HH:MM" |
| Paging | `pages_per_keyword` = 2; stop when the page is empty, adds nothing new, or (setting on) has only already-known jobs |
| Detail pages per scan | `max_details` = 40 total; per site cap: linkedin 4, linkedin_eu 4 (D65: LinkedIn throttles detail pages with 429); the rest is "queued" for the next scan |
| Description cache | jobs already in the DB with a description are never fetched again |
| Request headers | desktop browser User-Agent, `Accept-Language: lt,en;q=0.8` |
| Timeout | 25 s (robots.txt 15 s) |
| TLS | if certificate validation fails because of a missing CA store, fall back to the OS store / system tool |

Settings: `rate.interval_seconds`, `rate.per_host`, `rate.jitter`, `rate.max_retries`, `rate.cooldown_hours`,
`delay_seconds` (legacy), `stop_paging_when_no_new`.
