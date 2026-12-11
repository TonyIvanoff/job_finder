// Plan 9.4: the whole window on the mock backend — load, tabs by keyboard,
// a scan with progress and the finished toast, language switch, CV flow.
import { cleanup, fireEvent, render, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it } from 'vitest';
import App from './App.svelte';
import { setBackend } from './lib/api';
import { mockBackend } from './lib/mock';
import { app } from './lib/store.svelte';
import { toasts } from './lib/toast-store.svelte';

afterEach(() => {
  cleanup();
  toasts.splice(0);
  app.tab = 'results';
  app.history = null;
  app.favourites = null;
  app.archive = null;
  app.summary = null;
  app.results = null;
  app.settings = null;
  app.setLangLocal('en');
});

describe('App on the mock backend', () => {
  it('loads data, switches tabs by keyboard, scans and reloads', async () => {
    setBackend(mockBackend({ stepMs: 1 }));
    const r = render(App);
    await waitFor(() => expect(r.getByText(/New job ads \(3\)/)).toBeTruthy());
    expect(r.getByText(/Last scan:/)).toBeTruthy();
    expect(r.getAllByRole('article').length).toBe(3); // only the new job ads
    await fireEvent.click(r.getByRole('button', { name: 'Export CSV' }));
    await waitFor(() => expect(toasts.some((t) => t.text.startsWith('Saved to /mock'))).toBe(true));

    const results = r.getByRole('tab', { name: 'Results' });
    await fireEvent.keyDown(results, { key: 'ArrowRight' });
    expect(app.tab).toBe('history');
    await waitFor(() => expect(r.getByText(/matched in 6 scan/)).toBeTruthy());
    await fireEvent.keyDown(r.getByRole('tab', { name: 'Full history' }), { key: 'End' });
    expect(app.tab).toBe('settings');

    await fireEvent.click(r.getByRole('button', { name: /Scan/ }));
    await waitFor(() => expect(toasts.some((t) => t.text === '6 matching jobs, 0 new')).toBe(true));
    expect(app.tab).toBe('results');
    expect(app.scanning).toBe(false);
    await waitFor(() => expect(r.getByText(/No new job ads have been posted/)).toBeTruthy());
  });

  it('empty profile: Scan sends to Profile; upload and apply fill the queries', async () => {
    setBackend(mockBackend({ stepMs: 1, empty: true }));
    const r = render(App);
    await waitFor(() => expect(r.getByText(/Your search profile is empty/)).toBeTruthy());
    await waitFor(() => expect(r.getByText('No scans yet')).toBeTruthy());
    await fireEvent.click(r.getByRole('button', { name: /Scan/ }));
    await waitFor(() => expect(app.tab).toBe('profile'));
    expect(toasts[0].text).toContain('Upload a CV');

    const file = new File(['x'.repeat(300)], 'my-cv.pdf', { type: 'application/pdf' });
    const input = r.container.querySelector('input[type=file]') as HTMLInputElement;
    await fireEvent.change(input, { target: { files: [file] } });
    await waitFor(() => expect(r.getByText('my-cv.pdf')).toBeTruthy());
    expect(r.getByText(/Not applied yet/)).toBeTruthy();
    // The top bar's Apply button (the same action sits under the profile).
    const apply = r.getAllByRole('button', { name: 'Apply profile' })[0] as HTMLButtonElement;
    await waitFor(() => expect(apply.disabled).toBe(false));
    await fireEvent.click(apply);
    await waitFor(() => expect(app.profileEmpty).toBe(false));
    await waitFor(() => expect(r.getByRole('status').textContent).toContain('Profile applied'));
    expect(r.queryByText(/Not applied yet/)).toBeNull();
  });

  it('favourite and status from Results; Favourites and Archive tabs; clear archive (D63)', async () => {
    setBackend(mockBackend({ stepMs: 1 }));
    const r = render(App);
    await waitFor(() => expect(r.getAllByRole('article').length).toBe(3));
    const stat = (label: string): string | undefined =>
      r
        .getAllByRole('listitem')
        .find((li) => li.textContent?.endsWith(label))
        ?.textContent?.replace(label, '')
        .trim();
    expect(stat('Favourites')).toBe('0');

    const first = r.getAllByRole('article')[0];
    await fireEvent.click(first.querySelector('button[aria-label="Add to favourites"]') as HTMLButtonElement);
    await fireEvent.click([...first.querySelectorAll('button')].find((b) => b.textContent === 'Applied')!);
    await waitFor(() => expect(stat('Favourites')).toBe('1'));
    expect(stat('Applied')).toBe('1');

    await fireEvent.click(r.getByRole('tab', { name: 'Favourites' }));
    await waitFor(() => expect(r.getAllByRole('article').length).toBe(1));
    expect(r.getByRole('button', { name: /Applied/ }).getAttribute('aria-pressed')).toBe('true');

    await fireEvent.click(r.getByRole('tab', { name: 'Archive' }));
    await waitFor(() => expect(r.getAllByRole('article').length).toBe(2));
    // Favouriting an archived ad brings it back to the history.
    await fireEvent.click(r.getAllByRole('button', { name: 'Add to favourites' })[0]);
    await waitFor(() => expect(r.getAllByRole('article').length).toBe(1));
    await fireEvent.click(r.getByRole('button', { name: 'Clear archive' }));
    await fireEvent.click(r.getByRole('button', { name: 'Delete permanently' }));
    await waitFor(() => expect(r.getByText('The archive is empty.')).toBeTruthy());
    await waitFor(() => expect(toasts.some((t) => t.text === 'Deleted 1 archived job ads.')).toBe(true));

    await fireEvent.click(r.getByRole('tab', { name: 'Favourites' }));
    await waitFor(() => expect(r.getAllByRole('article').length).toBe(2));
  });

  it('language buttons switch the whole window', async () => {
    setBackend(mockBackend({ stepMs: 1 }));
    const r = render(App);
    await waitFor(() => expect(r.getByRole('tab', { name: 'Results' })).toBeTruthy());
    await fireEvent.click(r.getByRole('button', { name: 'Lietuvių' }));
    await waitFor(() => expect(r.getByRole('tab', { name: 'Rezultatai' })).toBeTruthy());
    expect(document.documentElement.lang).toBe('lt');
    await fireEvent.click(r.getByRole('button', { name: 'Русский' }));
    await waitFor(() => expect(r.getByRole('tab', { name: 'Результаты' })).toBeTruthy());
  });
});
