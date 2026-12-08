// Plan 9.3: job card (site data stays text), Results, Sources, Settings, reset.
import { cleanup, fireEvent, render } from '@testing-library/svelte';
import { afterEach, beforeAll, describe, expect, it } from 'vitest';
import { setBackend, type Backend } from '../lib/api';
import type { ResultItem } from '../lib/bindings/ResultItem';
import { app } from '../lib/store.svelte';
import HistoryTab from './HistoryTab.svelte';
import JobCard from './JobCard.svelte';
import ResetDialog from './ResetDialog.svelte';
import ResultsTab from './ResultsTab.svelte';
import SettingsTab from './SettingsTab.svelte';
import SourcesTab from './SourcesTab.svelte';

/** A result row. */
function item(over: Partial<ResultItem> = {}): ResultItem {
  return {
    job_id: 'j1',
    title: 'Rust Developer',
    company: 'Acme',
    url: 'https://example.com/j1',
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

describe('ResultsTab', () => {
  it('New and History sections with counts, and the filter', async () => {
    app.results = {
      run_id: 1,
      items: [item(), item({ job_id: 'j2', title: 'PM', company: 'Beta', is_new: false })],
    };
    const r = render(ResultsTab);
    expect(r.getByRole('heading', { name: 'New (1)' })).toBeTruthy();
    expect(r.getByRole('heading', { name: 'History (1)' })).toBeTruthy();
    await fireEvent.input(r.getByRole('searchbox'), { target: { value: 'beta' } });
    expect(r.getByRole('heading', { name: 'New (0)' })).toBeTruthy();
    expect(r.getByText('No new jobs in this scan.')).toBeTruthy();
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

describe('long lists (D60)', () => {
  it('Full history draws 100 cards at a time, filter searches all', async () => {
    app.history = Array.from({ length: 250 }, (_, i) => ({
      item: item({ job_id: `j${i}`, title: i === 240 ? 'Needle Manager' : `Job ${i}` }),
      times_matched: 1,
      in_latest: true,
      first_seen: '2026-12-01T08:00:00',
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
