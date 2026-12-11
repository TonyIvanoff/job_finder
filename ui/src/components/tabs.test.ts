// Plan 9.3: job card (site data stays text), Results, Sources, Settings, reset.
import { cleanup, fireEvent, render } from '@testing-library/svelte';
import { afterEach, beforeAll, describe, expect, it } from 'vitest';
import { setBackend, type Backend } from '../lib/api';
import type { HistoryItem } from '../lib/bindings/HistoryItem';
import type { ResultItem } from '../lib/bindings/ResultItem';
import type { SummaryView } from '../lib/bindings/SummaryView';
import { app } from '../lib/store.svelte';
import HistoryTab from './HistoryTab.svelte';
import JobCard from './JobCard.svelte';
import ResetDialog from './ResetDialog.svelte';
import ResultsTab from './ResultsTab.svelte';
import SettingsTab from './SettingsTab.svelte';
import SourcesTab from './SourcesTab.svelte';
import TopBar from './TopBar.svelte';

/** A result row. */
function item(over: Partial<ResultItem> = {}): ResultItem {
  return {
    job_id: 'j1',
    title: 'Rust Developer',
    company: 'Acme',
    url: 'https://example.com/j1',
    apply_url: 'https://example.com/apply/j1',
    favourite: false,
    status: '',
    archived_at: '',
    site: 'cvbankas',
    details: '',
    score: 0.734,
    fit: 0.61,
    sal_lo: 3000,
    sal_hi: 4000,
    sal_net: false,
    is_new: true,
    region: 'lt',
    geo: 'Vilnius',
    first_seen: '2026-12-01T08:00:00',
    last_seen: '2026-12-08T08:00:00',
    analysis: {
      matched: { backend: ['rust', 'sql'] },
      missing: ['frontend'],
      flags: ['language required: german'],
      custom: ['tokio'],
      role: 0.5,
      skills: 1,
      lang: 0,
      sen: 1,
    },
    ...over,
  };
}

/** An empty summary with the given counts. */
function summaryView(over: Partial<SummaryView> = {}): SummaryView {
  return {
    runs: [],
    latest_run: null,
    jobs_total: 0,
    matched_total: 0,
    runs_total: 0,
    favourites: 0,
    applied: 0,
    rejected: 0,
    archived: 0,
    sources: [],
    chart: [],
    zero_sources: [],
    ...over,
  };
}

/** A history row for `item`. */
function historyItem(it: ResultItem): HistoryItem {
  return {
    item: it,
    times_matched: 2,
    in_latest: false,
    first_seen: it.first_seen,
    first_run: 1,
    first_run_started: '2026-08-01T08:00:00',
  };
}

/** Calls made to the backend. */
const calls: { cmd: string; args?: Record<string, unknown> }[] = [];

beforeAll(() => {
  // jsdom has no modal dialogs.
  HTMLDialogElement.prototype.showModal = function (this: HTMLDialogElement) {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function (this: HTMLDialogElement) {
    this.open = false;
  };
  const backend: Backend = {
    invoke: async <T>(cmd: string, args?: Record<string, unknown>): Promise<T> => {
      calls.push({ cmd, args });
      if (cmd === 'parse_queries') return { items: [], total: 0, warnings: [] } as T;
      if (cmd === 'schedule_get') return { enabled: false, time: null } as T;
      if (cmd === 'save_settings') return { values: {} } as T;
      if (cmd === 'set_ui_scale') return null as T;
      if (cmd === 'set_favourite' || cmd === 'set_status') return null as T;
      if (cmd === 'get_summary') return summaryView() as T;
      if (cmd === 'get_favourites' || cmd === 'get_archive' || cmd === 'get_history') return [] as T;
      if (cmd === 'get_results') return { run_id: null, items: [] } as T;
      if (cmd === 'clear_archive') return 2 as T;
      throw { code: 'NOT_MOCKED', detail: cmd };
    },
    listen: async () => () => {},
    pickCv: async () => null,
    onFileDrop: async () => () => {},
  };
  setBackend(backend);
});

afterEach(() => {
  cleanup();
  calls.splice(0);
  app.results = null;
  app.summary = null;
  app.settings = null;
  app.favourites = null;
  app.archive = null;
  app.history = null;
});

describe('JobCard', () => {
  it('shows every §11.4 field; site markup stays text', () => {
    const r = render(JobCard, {
      props: { item: item({ title: '<img src=x onerror=alert(1)>Boss', company: '<b>Evil</b>' }) },
    });
    const el = r.container;
    expect(el.querySelector('img')).toBeNull();
    expect(el.querySelector('b')).toBeNull();
    expect(r.getByRole('button', { name: '<img src=x onerror=alert(1)>Boss' })).toBeTruthy();
    expect(el.textContent).toContain('<b>Evil</b>');
    expect(el.textContent).toContain('0.73');
    expect(el.textContent).toContain('fit 0.61');
    expect(el.textContent).toContain('NEW');
    expect(el.textContent).toContain('CVbankas');
    expect(el.textContent).toMatch(/3\s000–4\s000 €/);
    const tags = r.getAllByRole('listitem').map((li) => li.textContent?.replace(/\s+/g, ' ').trim());
    expect(tags).toEqual([
      '✓matched: backend: rust, sql',
      '✗missing: frontend',
      '⚠warning: requires german',
      '★your skill: tokio',
    ]);
    expect(r.getAllByRole('listitem')[0].getAttribute('title')).toBe('rust, sql');
  });

  it('opens the posting through open_target', async () => {
    const r = render(JobCard, { props: { item: item() } });
    await fireEvent.click(r.getByRole('button', { name: 'Rust Developer' }));
    expect(calls).toContainEqual({ cmd: 'open_target', args: { kind: 'url', url: 'https://example.com/j1' } });
  });
});

describe('JobCard marks and Apply (D63)', () => {
  it('favourite, applied / rejected toggle and update the card in place', async () => {
    app.results = { run_id: 1, items: [item()] };
    const r = render(JobCard, { props: { item: app.results.items[0] } });
    await fireEvent.click(r.getByRole('button', { name: 'Add to favourites' }));
    expect(calls).toContainEqual({ cmd: 'set_favourite', args: { jobId: 'j1', on: true } });
    expect(r.getByRole('button', { name: 'Remove from favourites' }).textContent).toBe('★');

    const applied = r.getByRole('button', { name: /Applied/ });
    const rejected = r.getByRole('button', { name: /Rejected/ });
    expect(applied.getAttribute('aria-pressed')).toBe('false');
    await fireEvent.click(applied);
    expect(calls).toContainEqual({ cmd: 'set_status', args: { jobId: 'j1', status: 'applied' } });
    expect(applied.getAttribute('aria-pressed')).toBe('true');
    await fireEvent.click(rejected);
    expect(applied.getAttribute('aria-pressed')).toBe('false');
    expect(rejected.getAttribute('aria-pressed')).toBe('true');
    await fireEvent.click(rejected);
    expect(calls).toContainEqual({ cmd: 'set_status', args: { jobId: 'j1', status: null } });
    expect(rejected.getAttribute('aria-pressed')).toBe('false');
    expect(
      calls.some((c) => c.cmd === 'get_summary'),
      'counts reload',
    ).toBe(true);
  });

  it('Apply opens the apply link, else the ad', async () => {
    const r = render(JobCard, { props: { item: item() } });
    const apply = r.getByRole('button', { name: /^Apply/ });
    expect(apply.getAttribute('title')).toBe('Open the application page');
    await fireEvent.click(apply);
    expect(calls).toContainEqual({ cmd: 'open_target', args: { kind: 'url', url: 'https://example.com/apply/j1' } });
    r.unmount();
    const plain = render(JobCard, { props: { item: item({ apply_url: 'https://example.com/j1' }) } });
    const ad = plain.getByRole('button', { name: /^Apply/ });
    expect(ad.getAttribute('title')).toMatch(/no separate application link/);
    await fireEvent.click(ad);
    expect(calls.filter((c) => c.cmd === 'open_target').pop()?.args?.url).toBe('https://example.com/j1');
  });
});

describe('Favourites and Archive tabs (D63)', () => {
  it('favourites: empty text, then the marked ads', () => {
    app.favourites = [];
    const r = render(HistoryTab, { props: { kind: 'favourites' } });
    expect(r.getByText(/No favourites yet/)).toBeTruthy();
    r.unmount();
    app.favourites = [historyItem(item({ favourite: true }))];
    const f = render(HistoryTab, { props: { kind: 'favourites' } });
    expect(f.getAllByRole('article')).toHaveLength(1);
    expect(f.getByRole('button', { name: 'Remove from favourites' })).toBeTruthy();
  });

  it('archive: hint, archived date, clear only after confirming', async () => {
    app.archive = [
      historyItem(item({ archived_at: '2026-11-01T08:00:00' })),
      historyItem(item({ job_id: 'j2', title: 'PM', archived_at: '2026-11-01T08:00:00' })),
    ];
    const r = render(HistoryTab, { props: { kind: 'archive' } });
    expect(r.getByText(/more than 90 days ago/)).toBeTruthy();
    expect(r.container.textContent).toContain('archived 2026-11-01 08:00');
    await fireEvent.click(r.getByRole('button', { name: 'Clear archive' }));
    expect(r.getByRole('alert').textContent).toContain('Delete 2 archived job ads permanently?');
    await fireEvent.click(r.getByRole('button', { name: 'Cancel' }));
    expect(calls.some((c) => c.cmd === 'clear_archive')).toBe(false);
    await fireEvent.click(r.getByRole('button', { name: 'Clear archive' }));
    await fireEvent.click(r.getByRole('button', { name: 'Delete permanently' }));
    expect(calls.some((c) => c.cmd === 'clear_archive')).toBe(true);
    await r.findByText('The archive is empty.');
  });
});

describe('ResultsTab', () => {
  it('shows only the new job ads, with the filter', async () => {
    app.results = {
      run_id: 1,
      items: [item(), item({ job_id: 'j2', title: 'PM', company: 'Beta', is_new: false })],
    };
    const r = render(ResultsTab);
    expect(r.getByRole('heading', { name: 'New job ads (1)' })).toBeTruthy();
    expect(r.getAllByRole('article')).toHaveLength(1);
    expect(r.queryByText('PM')).toBeNull();
    await fireEvent.input(r.getByRole('searchbox'), { target: { value: 'beta' } });
    expect(r.getByRole('heading', { name: 'New job ads (0)' })).toBeTruthy();
    expect(r.getByText('No new job ads match the filter.')).toBeTruthy();
  });

  it('no new job ads: says so and links to the full history', async () => {
    app.results = { run_id: 2, items: [item({ is_new: false })] };
    const r = render(ResultsTab);
    expect(r.getByText('No new job ads have been posted since the last scan.')).toBeTruthy();
    expect(r.queryAllByRole('article')).toHaveLength(0);
    await fireEvent.click(r.getByRole('button', { name: 'Open full history' }));
    expect(app.tab).toBe('history');
    app.tab = 'results';
  });

  it('CV uploaded but not applied: says so instead of asking to upload', async () => {
    app.settings = { keywords: [] };
    app.cvState = 'uploaded';
    const r = render(ResultsTab);
    expect(r.getByText(/uploaded but not applied yet/)).toBeTruthy();
    expect(r.queryByText(/Upload your CV/)).toBeNull();
    await fireEvent.click(r.getByRole('button', { name: 'Review and apply' }));
    expect(app.tab).toBe('profile');
    app.cvState = 'none';
  });

  it('empty profile state leads to the Profile tab', async () => {
    app.settings = { keywords: [] };
    app.tab = 'results';
    const r = render(ResultsTab);
    expect(r.getByText(/Your search profile is empty/)).toBeTruthy();
    await fireEvent.click(r.getByRole('button', { name: 'Upload CV' }));
    expect(app.tab).toBe('profile');
  });
});

describe('SourcesTab', () => {
  it('★ own portals and the zero-result warning', () => {
    app.portals = [{ id: 'abc', name: 'My board', url: 'https://x', pattern: null, region: 'lt', enabled: true }];
    app.summary = {
      runs: [],
      latest_run: 1,
      jobs_total: 0,
      matched_total: 0,
      runs_total: 1,
      favourites: 0,
      applied: 0,
      rejected: 0,
      archived: 0,
      sources: [
        { source: 'wwr', found: 0, requests: 1, state: { kind: 'ok' }, queued: 0, last_error: null },
        { source: 'custom_abc', found: 4, requests: 1, state: { kind: 'robots' }, queued: 0, last_error: null },
      ],
      chart: [],
      zero_sources: ['wwr'],
    };
    const r = render(SourcesTab);
    const rows = [...r.container.querySelectorAll('tbody tr')].map((tr) => tr.textContent ?? '');
    expect(rows[0]).toContain('We Work Remotely');
    expect(rows[0]).toContain('0 results in the last 3 scans');
    expect(rows[1]).toContain('★ My board');
    expect(rows[1]).toContain("blocked by the site's robots.txt");
    app.portals = [];
  });
});

describe('SettingsTab', () => {
  it('refuses to save without a region; saves a whitelisted patch', async () => {
    app.settings = { regions: ['lt'], keywords: ['rust'] };
    const r = render(SettingsTab);
    const lt = r.getByRole('checkbox', { name: /Lithuania — all formats/ });
    await fireEvent.click(lt);
    await fireEvent.click(r.getByRole('button', { name: 'Save' }));
    expect(r.getByRole('alert').textContent).toContain('Choose at least one region.');
    expect(calls.some((c) => c.cmd === 'save_settings')).toBe(false);
    await fireEvent.click(lt);
    await fireEvent.click(r.getByRole('button', { name: 'Save' }));
    await Promise.resolve();
    const save = calls.find((c) => c.cmd === 'save_settings');
    expect(save?.args?.patch).toMatchObject({ regions: ['lt'], salary: { target: 3000 } });
    expect(Object.keys(save?.args?.patch as object)).not.toContain('ui_lang');
  });
});

describe('ResetDialog', () => {
  it('Delete permanently only after the typed word; refused while scanning', async () => {
    const r = render(ResetDialog, { props: { onclose: () => {} } });
    const del = r.getByRole('button', { name: 'Delete permanently' }) as HTMLButtonElement;
    expect(del.disabled).toBe(true);
    const input = r.getByRole('textbox');
    await fireEvent.input(input, { target: { value: 'delet' } });
    expect(del.disabled).toBe(true);
    await fireEvent.input(input, { target: { value: 'delete' } });
    expect(del.disabled).toBe(false);
    app.scanning = true;
    await Promise.resolve();
    expect(del.disabled).toBe(true);
    app.scanning = false;
  });
});

describe('TopBar', () => {
  it('UI scale slider: 85–125 %, applied only on release, reset to 100 %', async () => {
    app.settings = { ui_scale: 1 };
    const r = render(TopBar);
    const slider = r.getByRole('slider', { name: 'Interface scale' }) as HTMLInputElement;
    expect([slider.min, slider.max, slider.step, slider.value]).toEqual(['85', '125', '5', '100']);
    // At 100 % the reset button keeps its place but is hidden (the slider never shifts).
    expect(r.getByText('Reset to 100%').style.visibility).toBe('hidden');
    // Dragging: WebKit fires change on every step; nothing is applied until the pointer is released.
    await fireEvent.pointerDown(slider);
    await fireEvent.input(slider, { target: { value: '90' } });
    await fireEvent.change(slider, { target: { value: '90' } });
    await fireEvent.input(slider, { target: { value: '110' } });
    await fireEvent.change(slider, { target: { value: '110' } });
    expect(r.getByText('110%')).toBeTruthy();
    // The page follows live while dragging; saving waits for the release.
    expect(document.documentElement.style.getPropertyValue('--ui-scale')).toBe('1.1');
    expect(calls.some((c) => c.cmd === 'set_ui_scale')).toBe(false);
    await fireEvent.pointerUp(window);
    expect(calls.filter((c) => c.cmd === 'set_ui_scale')).toEqual([{ cmd: 'set_ui_scale', args: { scale: 1.1 } }]);
    expect(app.scale).toBe(110);
    // Keyboard: each key release applies.
    await fireEvent.input(slider, { target: { value: '115' } });
    await fireEvent.keyUp(slider, { key: 'ArrowRight' });
    expect(app.scale).toBe(115);
    await fireEvent.click(r.getByRole('button', { name: 'Reset to 100%' }));
    expect(calls).toContainEqual({ cmd: 'set_ui_scale', args: { scale: 1 } });
    expect(app.scale).toBe(100);
  });
});

describe('HistoryTab', () => {
  it('groups by the scan that first showed a job, newest scan first', () => {
    const h = (id: string, run: number, started: string) => ({
      item: item({ job_id: id, title: `Job ${id}` }),
      times_matched: 1,
      in_latest: true,
      first_seen: started,
      first_run: run,
      first_run_started: started,
    });
    app.history = [
      h('a', 2, '2026-12-09T08:00:00'),
      h('b', 2, '2026-12-09T08:00:00'),
      h('c', 1, '2026-12-01T08:00:00'),
    ];
    const r = render(HistoryTab);
    const heads = r.getAllByRole('heading', { level: 2 }).map((e) => e.textContent?.trim());
    expect(heads.slice(1)).toEqual(['Scan 2026-12-09 08:00 · 2 jobs', 'Scan 2026-12-01 08:00 · 1 jobs']);
    const older = r.getByRole('region', { name: 'Scan 2026-12-01 08:00 · 1 jobs' });
    expect(older.textContent).toContain('Job c');
    expect(older.textContent).not.toContain('Job a');
    app.history = null;
  });
});

describe('long lists (D60)', () => {
  it('Full history draws 100 cards at a time, filter searches all', async () => {
    app.history = Array.from({ length: 250 }, (_, i) => ({
      item: item({ job_id: `j${i}`, title: i === 240 ? 'Needle Manager' : `Job ${i}` }),
      times_matched: 1,
      in_latest: true,
      first_seen: '2026-12-01T08:00:00',
      first_run: 1,
      first_run_started: '2026-12-01T08:00:00',
    }));
    const { getAllByRole, getByRole, queryByRole } = render(HistoryTab);
    const cards = () => getAllByRole('article').length;
    expect(cards()).toBe(100);
    await fireEvent.click(getByRole('button', { name: 'Show 100 more (150 left)' }));
    expect(cards()).toBe(200);
    await fireEvent.click(getByRole('button', { name: 'Show 50 more (50 left)' }));
    expect(cards()).toBe(250);
    expect(queryByRole('button', { name: /Show .* more/ })).toBeNull();
    await fireEvent.input(getByRole('searchbox'), { target: { value: 'needle' } });
    expect(cards()).toBe(1);
    expect(getByRole('button', { name: 'Needle Manager' })).toBeTruthy();
    app.history = null;
  });
});
