// Plan 9.1: tabs keyboard pattern, toasts, store reactions, error texts.
import { fireEvent, render } from '@testing-library/svelte';
import { createRawSnippet } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setBackend, type Backend } from './api';
import { errorMessage } from './i18n';
import { app } from './store.svelte';
import Tabs from './Tabs.svelte';
import { dismiss, toast, toasts, TOAST_MS } from './toast-store.svelte';

/** A backend answering from a table; unknown commands reject. */
function backend(answers: Record<string, unknown>, calls: string[] = []): Backend {
  return {
    invoke: async <T>(cmd: string): Promise<T> => {
      calls.push(cmd);
      if (cmd in answers) {
        const a = answers[cmd];
        if (a instanceof Error) throw { code: a.message, detail: '' };
        return a as T;
      }
      throw { code: 'NOT_MOCKED', detail: cmd };
    },
    listen: async () => () => {},
    pickCv: async () => null,
    onFileDrop: async () => () => {},
  };
}

describe('Tabs', () => {
  it('moves with arrows, Home/End and keeps one tab in the Tab order', async () => {
    let selected = 'a';
    const tabs = [
      { id: 'a', label: 'A' },
      { id: 'b', label: 'B' },
      { id: 'c', label: 'C' },
    ];
    const children = createRawSnippet(() => ({ render: () => '<p>panel</p>' }));
    const r = render(Tabs, {
      props: { tabs, selected, label: 'Sections', onselect: (id: string) => (selected = id), children },
    });
    const [a, b, c] = r.getAllByRole('tab');
    expect([a.tabIndex, b.tabIndex, c.tabIndex]).toEqual([0, -1, -1]);
    expect(a.getAttribute('aria-selected')).toBe('true');
    await fireEvent.keyDown(a, { key: 'ArrowRight' });
    expect(selected).toBe('b');
    await fireEvent.keyDown(a, { key: 'ArrowLeft' });
    expect(selected).toBe('c');
    await fireEvent.keyDown(a, { key: 'End' });
    expect(selected).toBe('c');
    await fireEvent.keyDown(c, { key: 'Home' });
    expect(selected).toBe('a');
    expect(r.getByRole('tabpanel').textContent).toContain('panel');
  });
});

describe('toasts', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());
  it('disappear after 6 s or when dismissed', () => {
    const a = toast('one');
    toast('two', 'error');
    expect(toasts.map((t) => t.text)).toEqual(['one', 'two']);
    dismiss(a);
    expect(toasts.length).toBe(1);
    vi.advanceTimersByTime(TOAST_MS);
    expect(toasts.length).toBe(0);
  });
});

describe('store', () => {
  beforeEach(() => {
    toasts.splice(0);
    app.tab = 'results';
  });

  it('maps menu actions to tabs', () => {
    app.onMenu('view_scans');
    expect(app.tab).toBe('scans');
    const before = app.focusPortal;
    app.onMenu('add_portal');
    expect([app.tab, app.focusPortal]).toEqual(['settings', before + 1]);
    app.onMenu('settings');
    expect(app.tab).toBe('settings');
  });

  it('sends NO_KEYWORDS to the Profile tab', async () => {
    setBackend(backend({ scan_start: new Error('NO_KEYWORDS') }));
    await app.startScan();
    expect(app.tab).toBe('profile');
    expect(toasts[0].kind).toBe('error');
    expect(toasts[0].text).toContain('Upload a CV');
  });

  it('a finished scan reloads and shows Results', async () => {
    const calls: string[] = [];
    setBackend(backend({ get_summary: null, get_results: { run_id: 1, items: [] } }, calls));
    app.tab = 'settings';
    app.scanning = true;
    await app.onFinished({ run_id: 1, shown: 3, new: 1, error: null });
    expect([app.tab, app.scanning]).toEqual(['results', false]);
    expect(calls).toEqual(['get_summary', 'get_results']);
    expect(toasts[0].text).toBe('3 matching jobs, 1 new');
  });

  it('keeps the last 60 log lines', () => {
    app.lines = [];
    for (let i = 0; i < 70; i++) app.onProgress({ kind: 'log', value: `l${i}` });
    expect(app.lines.length).toBe(60);
    expect(app.lines[0]).toBe('l10');
  });

  it('translates with the current language', () => {
    app.setLangLocal('lt');
    expect(app.t('tabs.results')).toBe('Rezultatai');
    app.setLangLocal('en');
  });
});

describe('error messages', () => {
  it('known code, unknown code', () => {
    expect(errorMessage('en', 'SCAN_RUNNING')).toBe('A scan is already running.');
    expect(errorMessage('lt', 'NOPE')).toContain('NOPE');
  });
});
