## 8. Settings (editable in the UI)

| Setting | Key | Default | UI control / rules |
|---|---|---|---|
| Interface language | `ui_lang` | `en` | EN/LT/RU buttons in the header + menu; only en/lt/ru accepted |
| Interface scale | `ui_scale` | `1.0` | slider in the top bar, 85–125 % in 5 % steps (+ "Reset to 100%"); the page scales live (root font size), so text, tables and controls all scale; the top bar itself keeps its size |
| Regions | `regions` | `["lt","eu"]` | checkboxes "🇱🇹 Lithuania — all formats", "🌍 Europe — remote"; at least one required |
| Search queries | `keywords` | `[]` | text area with quote parsing (§8.1), max 25, each ≤60 chars, case-insensitive dedupe |
| Skills & abilities | `profile.custom_skills` | `[]` | same parser, max 60 |
| Stop words | `exclude` | `[]` | comma-separated |
| Score threshold | `min_score` | 0.5 | number 0–1, step 0.05 |
| Fit threshold | `min_fit` | 0.4 | number 0–1, step 0.05 |
| Salary min / target / max | `salary.min/target/max` | 0 / 3000 / 0 | € gross per month, 0 = no limit; target forced ≥ min |
| No salary stated | `salary.include_unknown` | show | show / hide |
| "New" window | `new_window_hours` | 24 | |
| Skip ads older than (days) | `max_age_days` | 30 | 0–365, 0 = no limit (§5) |
| Strict remote eligibility | `strict_eu_eligibility` | on | checkbox |
| Sources | `sites` | all 10 | checkbox per built-in source with LT/EU tag |
| Own portals | `custom_sources` | `[]` | separate section (§3.2) |
| Daily scan | (OS scheduler) | off | checkbox + time (HH:MM) + Apply (§9) |

Advanced (config file only): `locations`, `linkedin_location`, `linkedin_eu_location`, `wwr_feeds`, `fx_to_eur`,
`pages_per_keyword`, `max_details`, `max_details_per_site`, `rate.*`, `linkedin_combine_keywords`,
`stop_paging_when_no_new`, `salary.unknown_score`, `salary.net_to_gross`, `criteria`, `ahp_matrix`, all of
`profile.*`. Dictionary keys `skill_groups`, `title_red_flags`, `max_details_per_site` replace the default
instead of merging.
(optional) An "Advanced" settings page for AHP matrix, fit weights, rates (with limits that never go below
the polite defaults), FX rates.

After saving: "✅ Saved — applies from the next scan" and a "Re-score found jobs" button (if a scan exists).

### 8.1 Query / skill input parser

- Separators: whitespace, `,`, `;`. Quoted phrases (`"…"`, `“…”`, `„…“`, `«…»`, `‟…”`) are one item.
- Collapse spaces, dedupe case-insensitively, truncate items to 60 chars, cap at max.
- Live preview under the field: "Recognized queries: N" + chips; warnings for unclosed quote and over-max; note:
  "Each query is a separate search on every site: the more queries, the longer the scan" (skills: "Skills don't
  make the scan longer").
- Display back: multi-word items in quotes.
