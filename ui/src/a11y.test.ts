// Plan 10.2: axe-core over every tab of the window (mock backend), both
// with data and empty. Colour contrast is checked in theme.test.ts (jsdom
// has no layout), so that rule is off here.
import { cleanup, fireEvent, render, waitFor } from '@testing-library/svelte';
import axe from 'axe-core';
import { tick } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';
import App from './App.svelte';
import { setBackend } from './lib/api';
import { mockBackend } from './lib/mock';
import { app, TABS } from './lib/store.svelte';

/** axe violations as readable lines. */
async function violations(el: Element): Promise<string[]> {
  const r = await axe.run(el, { rules: { 'color-contrast': { enabled: false } } });
  return r.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(' ')).join(', ')}`);
}

afterEach(() => {
  cleanup();
  app.tab = 'results';
  app.summary = null;
  app.results = null;
  app.settings = null;
  app.history = null;
});

describe('accessibility (axe)', () => {
  for (const empty of [false, true]) {
    it(`every tab, ${empty ? 'empty' : 'with data'}`, async () => {
      setBackend(mockBackend({ stepMs: 1, empty }));
      const r = render(App);
      await waitFor(() => expect(app.settings).not.toBeNull());
      const found: string[] = [];
      for (const tab of TABS) {
        app.tab = tab;
        await tick();
        await new Promise((res) => setTimeout(res, 300));
        found.push(...(await violations(document.body)).map((v) => `[${tab}] ${v}`));
      }
      expect(found).toEqual([]);
      r.unmount();
    });
  }
});

describe('keyboard and focus', () => {
  it('skip link points at the focusable main area', async () => {
    setBackend(mockBackend({ stepMs: 1 }));
    const r = render(App);
    const skip = r.getByRole('link', { name: 'Skip to content' });
    expect(skip.getAttribute('href')).toBe('#main');
    const main = document.getElementById('main');
    expect(main?.tagName).toBe('MAIN');
    expect(main?.getAttribute('tabindex')).toBe('-1');
  });

  it('reset dialog: starts in the word field, Cancel gives focus back', async () => {
    HTMLDialogElement.prototype.showModal = function (this: HTMLDialogElement) {
      this.open = true;
    };
    HTMLDialogElement.prototype.close = function (this: HTMLDialogElement) {
      this.open = false;
      this.dispatchEvent(new Event('close'));
    };
    setBackend(mockBackend({ stepMs: 1 }));
    app.tab = 'settings';
    const r = render(App);
    await waitFor(() => expect(app.settings).not.toBeNull());
    const open = r.getByRole('button', { name: /Delete all data/ });
    open.focus();
    await fireEvent.click(open);
    const dialog = await r.findByRole('dialog');
    expect(document.activeElement).toBe(dialog.querySelector('input'));
    await fireEvent.click(r.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(r.queryByRole('dialog')).toBeNull());
    expect(document.activeElement).toBe(open);
  });
});
