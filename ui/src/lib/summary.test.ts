import { describe, expect, it } from 'vitest';
import type { SummaryView } from './bindings/SummaryView';
import { cards, chartGeometry, CHART_SLOTS, dateTimeText, latestRun, shortDate } from './summary';

/** A summary with one finished run. */
function summary(): SummaryView {
  return {
    runs: [
      { id: 2, started: '2026-12-01T08:00:00Z', finished: null, regions: 'lt', status: 'running', stats: null },
      {
        id: 1,
        started: '2026-11-30T08:00:00Z',
        finished: '2026-11-30T08:20:00Z',
        regions: 'lt,eu',
        status: 'done',
        stats: { raw: 400, shown: 12, new: 3 },
      },
    ],
    latest_run: 1,
    jobs_total: 900,
    matched_total: 40,
    runs_total: 2,
    favourites: 4,
    applied: 2,
    rejected: 1,
    archived: 7,
    sources: [],
    chart: [],
    zero_sources: [],
  };
}

describe('summary helpers', () => {
  it('dates', () => {
    expect(dateTimeText('garbage')).toBe('garbage');
    expect(dateTimeText('2026-11-30T08:20:00')).toBe('2026-11-30 08:20');
    expect(shortDate('2026-11-30T08:20:00')).toBe('11-30');
    expect(shortDate('x')).toBe('');
  });

  it('latest run and cards', () => {
    expect(latestRun(summary())?.id).toBe(1);
    expect(cards(summary()).map((c) => c.value)).toEqual([12, 3, 400, 40, 900, 2, 4, 2, 1]);
    expect(cards(null).every((c) => c.value === null)).toBe(true);
    const s = summary();
    s.latest_run = null;
    expect(cards(s).map((c) => c.value)).toEqual([null, null, null, 40, 900, 2, 4, 2, 1]);
  });

  it('chart geometry: newest 20, scaled, new ≤ shown', () => {
    const bars = Array.from({ length: 25 }, (_, i) => ({
      run_id: i,
      started: '2026-11-30T08:00:00',
      shown: i,
      new: i === 24 ? 99 : 1,
    }));
    const g = chartGeometry(bars, 400, 100);
    expect(g.length).toBe(CHART_SLOTS);
    expect(g[0].bar.run_id).toBe(5);
    expect(g[19].shownH).toBe(100);
    expect(g[19].newH).toBe(100);
    expect(g[1].x).toBeGreaterThan(g[0].x);
    expect(chartGeometry([], 400, 100)).toEqual([]);
    expect(chartGeometry([{ run_id: 1, started: '', shown: 0, new: 0 }], 400, 100)[0].shownH).toBe(0);
  });
});
