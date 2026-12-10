// Pure helpers for the tabs (spec §11.4): filtering, job card texts, source
// and run status, query display. Translation is passed in as `t`.

import type { ResultItem } from './bindings/ResultItem';

/** A translate function. */
export type T = (key: string, params?: Record<string, string>) => string;

/** Built-in sources (spec §3.1): key, label, region tag. */
export const SITES: readonly { key: string; label: string; region: 'lt' | 'eu' }[] = [
  { key: 'linkedin', label: 'LinkedIn', region: 'lt' },
  { key: 'cvbankas', label: 'CVbankas', region: 'lt' },
  { key: 'cvonline', label: 'CV-Online', region: 'lt' },
  { key: 'cvmarket', label: 'CVmarket', region: 'lt' },
  { key: 'cvlt', label: 'CV.lt', region: 'lt' },
  { key: 'linkedin_eu', label: 'LinkedIn (EU)', region: 'eu' },
  { key: 'jobicy', label: 'Jobicy', region: 'eu' },
  { key: 'himalayas', label: 'Himalayas', region: 'eu' },
  { key: 'remoteok', label: 'Remote OK', region: 'eu' },
  { key: 'wwr', label: 'We Work Remotely', region: 'eu' },
];

/** Display name of a source key (own portals: `portalNames`, shown with ★). */
export function siteLabel(key: string, portalNames: Record<string, string> = {}): string {
  const site = SITES.find((s) => s.key === key);
  if (site) return site.label;
  const name = portalNames[key] ?? portalNames[key.replace(/^custom_/, '')];
  return name ? `★ ${name}` : key;
}

/** Items whose title, company, site or location contain every word of `query`. */
export function filterItems<I extends Pick<ResultItem, 'title' | 'company' | 'site' | 'geo'>>(
  items: I[],
  query: string,
): I[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return items;
  return items.filter((i) => {
    const hay = `${i.title} ${i.company} ${i.site} ${i.geo}`.toLowerCase();
    return words.every((w) => hay.includes(w));
  });
}

/** A Full history group: the jobs one scan showed first. */
export interface RunGroup<R> {
  /** Run id. */
  run: number;
  /** When the run started (ISO). */
  started: string;
  /** Its jobs, in input order. */
  rows: R[];
}

/** Group rows by the scan that first showed them, newest scan first; row order inside a group is kept. */
export function groupByRun<R extends { first_run: number; first_run_started: string }>(rows: R[]): RunGroup<R>[] {
  const by = new Map<number, RunGroup<R>>();
  for (const r of rows) {
    let g = by.get(r.first_run);
    if (!g) {
      g = { run: r.first_run, started: r.first_run_started, rows: [] };
      by.set(r.first_run, g);
    }
    g.rows.push(r);
  }
  return [...by.values()].sort((a, b) => b.run - a.run);
}

/** Split into New (never seen before) and History. */
export function splitNew<I extends Pick<ResultItem, 'is_new'>>(items: I[]): { fresh: I[]; seen: I[] } {
  return { fresh: items.filter((i) => i.is_new), seen: items.filter((i) => !i.is_new) };
}

/** 0–1 with two decimals ("0.73"); out-of-range values clamped. */
export function dec2(x: number): string {
  return (Number.isFinite(x) ? Math.min(1, Math.max(0, x)) : 0).toFixed(2);
}

/** Region tag of a result. */
export function regionText(region: string, t: T): string {
  return region === 'eu' ? `🌍 ${t('card.region_eu')}` : `🇱🇹 ${t('card.region_lt')}`;
}

/** Translate a stored English flag (spec §11.6); unknown flags shown as stored. */
export function flagText(flag: string, t: T): string {
  const lang = /^language required: (.+)$/.exec(flag);
  if (lang) return t('card.flag_language', { lang: lang[1] });
  if (flag === 'below your level') return t('card.flag_below');
  if (flag === 'title-only analysis') return t('card.flag_title_only');
  const key = `card.red_flag.${flag}`;
  const text = t(key);
  return text === key ? flag : text;
}

/** Translate a skill group name if the tables know it, else as stored. */
export function groupText(group: string, t: T): string {
  const key = `groups.${group}`;
  const text = t(key);
  return text === key ? group : text;
}

/** One source status as stored with the run. */
export interface SourceRow {
  source: string;
  found: number;
  requests: number;
  state: { kind: string; until?: string };
  queued: number;
  last_error: string | null;
}

/** The per-source rows of the summary's `sources` (an object keyed by source, or a list). */
export function sourceRows(sources: unknown): SourceRow[] {
  const list: unknown[] = Array.isArray(sources)
    ? sources
    : typeof sources === 'object' && sources !== null
      ? Object.entries(sources as Record<string, unknown>).map(([k, v]) => ({ source: k, ...(v as object) }))
      : [];
  return list
    .filter((x): x is Record<string, unknown> => typeof x === 'object' && x !== null)
    .map((x) => ({
      source: String(x.source ?? ''),
      found: Number(x.found ?? 0),
      requests: Number(x.requests ?? 0),
      state:
        typeof x.state === 'object' && x.state !== null
          ? (x.state as { kind: string; until?: string })
          : { kind: 'ok' },
      queued: Number(x.queued ?? 0),
      last_error: typeof x.last_error === 'string' ? x.last_error : null,
    }));
}

/** Status text of a source: "✅ ok" or "⏸ message". */
export function sourceStatus(s: SourceRow, t: T, fmtDate: (iso: string) => string): string {
  switch (s.state.kind) {
    case 'ok':
      return `✅ ${t('sources.ok')}`;
    case 'paused_until':
      return `⏸ ${t('sources.paused', { until: fmtDate(s.state.until ?? '') })}`;
    case 'robots':
      return `⏸ ${t('sources.robots')}`;
    default:
      return `⏸ ${t('sources.error')}${s.last_error ? `: ${s.last_error}` : ''}`;
  }
}

/** Status icon of a run (spec §11.4 Scans). */
export function runIcon(status: string): string {
  return status === 'done' ? '✅' : status === 'running' ? '⏳' : '⛔';
}

/** Items for display: multi-word ones in quotes (spec §8.1). */
export function queryDisplay(items: unknown): string {
  if (!Array.isArray(items)) return '';
  return items
    .filter((x): x is string => typeof x === 'string')
    .map((x) => (/\s/.test(x) ? `"${x}"` : x))
    .join(', ');
}

/** Stop words to and from their comma-separated field. */
export function splitComma(text: string): string[] {
  return text
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean);
}

/** Location and work-mode details as one line, without empty or repeated parts (case-insensitive). */
export function placeText(...parts: (string | null | undefined)[]): string {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const p of parts) {
    const t = (p ?? '').trim();
    if (t && !seen.has(t.toLowerCase())) {
      seen.add(t.toLowerCase());
      out.push(t);
    }
  }
  return out.join(' · ');
}

/** Job cards drawn at a time; "Show more" adds the next page (keeps 50k-row history responsive, D60). */
export const PAGE = 100;

/** How many more cards the next "Show more" adds: up to one page of what is still hidden. */
export function moreCount(total: number, shown: number): number {
  return Math.min(PAGE, Math.max(0, total - shown));
}
