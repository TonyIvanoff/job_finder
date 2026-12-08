// Pure display helpers for the Results list (plan M4). No I/O.

import type { CmdError } from './bindings/CmdError';
import type { ResultItem } from './bindings/ResultItem';

/** Thousands with a thin space: 4500 → "4 500". */
function thousands(n: number): string {
  return String(Math.round(n)).replace(/\B(?=(\d{3})+(?!\d))/g, ' ');
}

/**
 * Monthly gross salary as text, or `null` when unknown. A range shows both
 * bounds; salaries converted from take-home pay get a leading "≈".
 */
export function salaryText(item: Pick<ResultItem, 'sal_lo' | 'sal_hi' | 'sal_net'>): string | null {
  const lo = item.sal_lo;
  const hi = item.sal_hi;
  if (lo === null && hi === null) {
    return null;
  }
  const approx = item.sal_net ? '≈ ' : '';
  if (lo !== null && hi !== null && lo !== hi) {
    return `${approx}${thousands(lo)}–${thousands(hi)} €`;
  }
  return `${approx}${thousands((lo ?? hi) as number)} €`;
}

/** Score 0–1 as a whole percentage: 0.734 → "73". */
export function scoreText(score: number): string {
  return String(Math.round(Math.min(1, Math.max(0, score)) * 100));
}

/** The stable code of an `invoke` rejection (a `CmdError` or anything else). */
export function errorCode(e: unknown): string {
  if (typeof e === 'object' && e !== null && typeof (e as CmdError).code === 'string') {
    return (e as CmdError).code;
  }
  return 'unknown';
}

/** Elapsed seconds since an RFC 3339 start, never negative; 0 if unparsable. */
export function elapsedSecs(startedAt: string, nowMs: number): number {
  const start = Date.parse(startedAt);
  return Number.isNaN(start) ? 0 : Math.max(0, Math.floor((nowMs - start) / 1000));
}

/** Split seconds into whole minutes and the remaining seconds. */
export function minSec(secs: number): { min: string; sec: string } {
  const s = Math.max(0, Math.floor(secs));
  return { min: String(Math.floor(s / 60)), sec: String(s % 60) };
}
