import { describe, expect, it } from 'vitest';
import {
  dec2,
  filterItems,
  flagText,
  groupText,
  moreCount,
  PAGE,
  placeText,
  queryDisplay,
  regionText,
  runIcon,
  siteLabel,
  sourceRows,
  sourceStatus,
  splitComma,
  splitNew,
  groupByRun,
} from './jobs';
import { translate } from './i18n';

const t = (k: string, p: Record<string, string> = {}) => translate('en', k, p);
const lt = (k: string, p: Record<string, string> = {}) => translate('lt', k, p);

describe('jobs helpers', () => {
  const items = [
    { title: 'Rust Developer', company: 'Acme', site: 'cvbankas', geo: 'Vilnius', is_new: true },
    { title: 'Project Manager', company: 'Beta', site: 'linkedin', geo: 'Kaunas', is_new: false },
  ];

  it('filter on title, company, site and location; every word must match', () => {
    expect(filterItems(items, '')).toHaveLength(2);
    expect(filterItems(items, 'kaunas').map((i) => i.company)).toEqual(['Beta']);
    expect(filterItems(items, 'ACME rust')).toHaveLength(1);
    expect(filterItems(items, 'acme kaunas')).toHaveLength(0);
  });

  it('new vs history', () => {
    const s = splitNew(items);
    expect([s.fresh.length, s.seen.length]).toEqual([1, 1]);
  });

  it('groups history by first scan, newest first, order kept', () => {
    const row = (id: string, run: number) => ({ id, first_run: run, first_run_started: `t${run}` });
    const g = groupByRun([row('a', 1), row('b', 3), row('c', 1), row('d', 2), row('e', 3)]);
    expect(g.map((x) => [x.run, x.started, x.rows.map((r) => r.id).join('')])).toEqual([
      [3, 't3', 'be'],
      [2, 't2', 'd'],
      [1, 't1', 'ac'],
    ]);
    expect(groupByRun([])).toEqual([]);
  });

  it('numbers and labels', () => {
    expect([dec2(0.734), dec2(2), dec2(NaN)]).toEqual(['0.73', '1.00', '0.00']);
    expect(siteLabel('wwr')).toBe('We Work Remotely');
    expect(siteLabel('custom_abc', { abc: 'My board' })).toBe('★ My board');
    expect(siteLabel('zzz')).toBe('zzz');
    expect(regionText('eu', t)).toContain('EU');
    expect([runIcon('done'), runIcon('running'), runIcon('interrupted')]).toEqual(['✅', '⏳', '⛔']);
  });

  it('flags and groups translated; unknown ones as stored', () => {
    expect(flagText('language required: german', t)).toBe('requires german');
    expect(flagText('below your level', lt)).not.toBe('below your level');
    expect(flagText('sales', t)).toBe('sales role');
    expect(flagText('whatever', t)).toBe('whatever');
    expect(groupText('my own group', t)).toBe('my own group');
  });

  it('source rows from an object or a list, and status text', () => {
    const rows = sourceRows({
      cvbankas: { found: 3, requests: 2, state: { kind: 'ok' }, queued: 0, last_error: null },
      wwr: { found: 0, requests: 1, state: { kind: 'paused_until', until: 'X' }, queued: 1, last_error: null },
    });
    expect(rows.map((r) => r.source)).toEqual(['cvbankas', 'wwr']);
    expect(sourceStatus(rows[0], t, (d) => d)).toBe('✅ ok');
    expect(sourceStatus(rows[1], t, (d) => `<${d}>`)).toBe('⏸ paused until <X>');
    expect(sourceRows([{ source: 'x', state: { kind: 'error' }, last_error: 'boom' }])[0].last_error).toBe('boom');
    expect(
      sourceStatus(sourceRows([{ source: 'x', state: { kind: 'error' }, last_error: 'boom' }])[0], t, (d) => d),
    ).toBe('⏸ error: boom');
    expect(sourceRows(null)).toEqual([]);
  });

  it('query display and comma lists', () => {
    expect(queryDisplay(['rust', 'project manager'])).toBe('rust, "project manager"');
    expect(queryDisplay('x')).toBe('');
    expect(splitComma(' junior, , intern ')).toEqual(['junior', 'intern']);
  });
});

describe('placeText', () => {
  it('drops empty and repeated parts', () => {
    expect(placeText('Vilnius, Lithuania', 'vilnius, lithuania ')).toBe('Vilnius, Lithuania');
    expect(placeText('Vilnius', 'Hybrid')).toBe('Vilnius · Hybrid');
    expect(placeText(null, '', undefined)).toBe('');
  });
});

describe('moreCount', () => {
  it('adds up to one page of the hidden rest', () => {
    expect(moreCount(250, PAGE)).toBe(PAGE);
    expect(moreCount(250, 200)).toBe(50);
    expect(moreCount(80, PAGE)).toBe(0);
  });
});
