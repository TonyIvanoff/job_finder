// Pure helpers for the header, stats cards and chart (spec §11.1–11.2).

import type { ChartBar } from './bindings/ChartBar';
import type { RunView } from './bindings/RunView';
import type { SummaryView } from './bindings/SummaryView';

/** Two digits. */
function pad(n: number): string {
  return String(n).padStart(2, '0');
}

/** Local "YYYY-MM-DD HH:MM" of an RFC 3339 time; the input itself if unparsable. */
export function dateTimeText(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** Local "MM-DD" for chart labels. */
export function shortDate(iso: string): string {
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? '' : `${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** The latest completed run, if any. */
export function latestRun(s: SummaryView | null): RunView | null {
  if (!s || s.latest_run === null) return null;
  return s.runs.find((r) => r.id === s.latest_run) ?? null;
}

/** One stats card: i18n key and value. */
export interface Card {
  key: string;
  value: number | null;
}

/** The cards, in spec order (the user's favourites / applied / rejected last); `null` = no data yet. */
export function cards(s: SummaryView | null): Card[] {
  const stats = latestRun(s)?.stats ?? null;
  const stat = (k: string): number | null => (stats && typeof stats[k] === 'number' ? stats[k] : null);
  return [
    { key: 'stats.shown_last', value: stat('shown') },
    { key: 'stats.new_last', value: stat('new') },
    { key: 'stats.collected', value: stat('raw') },
    { key: 'stats.matched_total', value: s ? s.matched_total : null },
    { key: 'stats.jobs_total', value: s ? s.jobs_total : null },
    { key: 'stats.runs_total', value: s ? s.runs_total : null },
    { key: 'stats.favourites', value: s ? s.favourites : null },
    { key: 'stats.applied', value: s ? s.applied : null },
    { key: 'stats.rejected', value: s ? s.rejected : null },
  ];
}

/** Chart slots (spec: last 20 completed scans). */
export const CHART_SLOTS = 20;

/** One drawn bar pair. */
export interface BarGeom {
  bar: ChartBar;
  x: number;
  width: number;
  shownH: number;
  newH: number;
  label: string;
}

/**
 * Geometry of the bar chart: one slot per scan (at most [`CHART_SLOTS`],
 * the newest), heights scaled to the largest "shown", `new` never above
 * `shown`.
 */
export function chartGeometry(bars: ChartBar[], width: number, height: number): BarGeom[] {
  const last = bars.slice(-CHART_SLOTS);
  const max = Math.max(1, ...last.map((b) => b.shown));
  const slot = width / CHART_SLOTS;
  const barW = slot * 0.7;
  return last.map((bar, i) => ({
    bar,
    x: i * slot + (slot - barW) / 2,
    width: barW,
    shownH: (bar.shown / max) * height,
    newH: (Math.min(bar.new, bar.shown) / max) * height,
    label: shortDate(bar.started),
  }));
}
