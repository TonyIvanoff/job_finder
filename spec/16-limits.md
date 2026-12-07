## 16. Known limitations and ideas

Limitations to keep in mind:
- Portals change HTML; parsers break silently → Sources tab shows status. per-source "last success"
  date and a warning when a source returns 0 results several scans in a row.
- JS-only / login / bot-protected sites are not supported for custom portals.
- CV parsing and matching are keyword-based, not semantic.

Optional ideas (after v1):
- Mark jobs as *applied / hidden / favourite* with notes.
- Job detail side panel with the cached description and highlighted matched terms.
- Per-job "why hidden" view for filtered-out jobs (data already stored in `results.drop_reason`).
- Configurable search regions beyond Lithuania (country/city presets).
- Import/export of settings and portals.
- Optional semantic matching (D10) (local embeddings) — must stay offline and private.
