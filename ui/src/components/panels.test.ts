// Plan 9.2: header, chart (with table alternative), progress panel, close banner.
import { cleanup, render } from '@testing-library/svelte';
import { afterEach, describe, expect, it } from 'vitest';
import { app } from '../lib/store.svelte';
import Chart from './Chart.svelte';
import Header from './Header.svelte';
import ProgressPanel from './ProgressPanel.svelte';
import Stats from './Stats.svelte';

afterEach(() => {
  cleanup();
  app.summary = null;
  app.scanning = false;
  app.otherProcess = false;
  app.closeBlocked = false;
  app.lines = [];
  app.phase = null;
  app.startedAt = null;
});

describe('Header', () => {
  it('no scans yet, then the last scan; Scan disabled while busy', () => {
    const r = render(Header);
    expect(r.getByText('No scans yet')).toBeTruthy();
    expect((r.getByRole('button', { name: /Scan/ }) as HTMLButtonElement).disabled).toBe(false);
    r.unmount();
    app.summary = {
      runs: [
        {
          id: 1,
          started: '2026-11-30T08:00:00',
          finished: '2026-11-30T08:20:00',
          regions: 'lt',
          status: 'done',
          stats: null,
        },
      ],
      latest_run: 1,
      jobs_total: 0,
      matched_total: 0,
      runs_total: 1,
      favourites: 0,
      applied: 0,
      rejected: 0,
      archived: 0,
      sources: [],
      chart: [],
      zero_sources: [],
    };
    app.otherProcess = true;
    const r2 = render(Header);
    expect(r2.getByText('Last scan: 2026-11-30 08:20')).toBeTruthy();
    const scan = r2.getByRole('button', { name: /Scanning/ }) as HTMLButtonElement;
    expect(scan.disabled).toBe(true);
    expect(r2.getByRole('button', { name: 'English' }).getAttribute('aria-pressed')).toBe('true');
  });
});

describe('Chart', () => {
  it('empty state', () => {
    const r = render(Chart, { props: { bars: [] } });
    expect(r.getByText('The chart appears after the first scan.')).toBeTruthy();
    expect(r.container.querySelector('svg')).toBeNull();
  });

  it('bars with tooltips and the same data as a table', () => {
    const bars = [
      { run_id: 1, started: '2026-11-29T08:00:00', shown: 10, new: 4 },
      { run_id: 2, started: '2026-11-30T08:00:00', shown: 5, new: 1 },
    ];
    const r = render(Chart, { props: { bars } });
    const titles = [...r.container.querySelectorAll('svg title')].map((t) => t.textContent);
    expect(titles).toEqual(['2026-11-29 08:00: matches 10, new 4', '2026-11-30 08:00: matches 5, new 1']);
    expect(r.container.querySelectorAll('rect').length).toBe(4);
    const rows = [...r.container.querySelectorAll('tbody tr')].map((tr) => tr.textContent);
    expect(rows).toEqual(['2026-11-29 08:00104', '2026-11-30 08:0051']);
  });
});

describe('Stats', () => {
  it('nine cards, dashes before the first scan', () => {
    const r = render(Stats);
    expect(r.getAllByRole('listitem').length).toBe(9);
    expect(r.getAllByText('—').length).toBe(9);
  });
});

describe('ProgressPanel', () => {
  it('hidden when idle', () => {
    const r = render(ProgressPanel, { props: { nowMs: 0 } });
    expect(r.container.textContent?.trim()).toBe('');
  });

  it('phase, elapsed, log and the close banner while scanning', () => {
    app.scanning = true;
    app.closeBlocked = true;
    app.phase = 'details';
    app.startedAt = '2026-12-08T10:00:00Z';
    app.lines = ['one', '<b>two</b>'];
    const r = render(ProgressPanel, { props: { nowMs: Date.parse('2026-12-08T10:02:05Z') } });
    expect(r.getByRole('alert').textContent).toContain('will close only after');
    expect(r.getByText('② Opening full descriptions')).toBeTruthy();
    expect(r.getByText('2 min 5 s')).toBeTruthy();
    const log = r.container.querySelector('pre');
    expect(log?.textContent).toBe('one\n<b>two</b>');
    expect(log?.querySelector('b')).toBeNull();
  });

  it('another process: its state and no banner', () => {
    app.otherProcess = true;
    const r = render(ProgressPanel, { props: { nowMs: 0 } });
    expect(r.getByText(/another window or in the background/)).toBeTruthy();
    expect(r.queryByRole('alert')).toBeNull();
  });
});
