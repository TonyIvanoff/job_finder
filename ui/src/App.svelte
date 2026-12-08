<script lang="ts">
  // The main window (spec §11): header, scan progress, tabs, toasts. State
  // lives in `lib/store.svelte.ts`; site data is shown as text only (never
  // {@html}).
  import { onMount } from 'svelte';
  import { api } from './lib/api';
  import { elapsedSecs, minSec, salaryText, scoreText } from './lib/format';
  import { LANGUAGES } from './lib/i18n';
  import { app, TABS, type Tab } from './lib/store.svelte';
  import Tabs from './lib/Tabs.svelte';
  import Toasts from './lib/Toasts.svelte';

  /** Now, ticking every second for the elapsed time. */
  let nowMs = $state(Date.now());

  const busy = $derived(app.scanning || app.otherProcess);
  const tabs = $derived(TABS.map((id) => ({ id, label: app.t(`tabs.${id}`) })));

  onMount(() => {
    const tick = setInterval(() => (nowMs = Date.now()), 1000);
    let stop: (() => void) | undefined;
    void app.start().then((s) => (stop = s));
    return () => {
      clearInterval(tick);
      stop?.();
    };
  });

  /** Open a job link (checked again in Rust). */
  function openJob(url: string): void {
    api.open('url', url).catch(app.fail);
  }

  /** Choose a tab (loads the history on first visit). */
  function select(id: string): void {
    app.tab = id as Tab;
    if (id === 'history' && app.history === null) void app.loadHistory();
  }
</script>

<header>
  <div>
    <h1>JobFinder</h1>
    <p class="muted">
      {app.t('app.subtitle')}{#if app.info}&nbsp;· v{app.info.version}{/if}
    </p>
  </div>
  <div class="lang" role="group" aria-label={app.t('app.language')}>
    {#each LANGUAGES as l (l)}
      <button type="button" class="secondary" aria-pressed={app.lang === l} onclick={() => app.chooseLang(l)}
        >{l.toUpperCase()}</button
      >
    {/each}
  </div>
</header>

<main>
  <section class="scan" aria-live="polite">
    <button class="primary" onclick={() => app.startScan()} disabled={busy}>
      {busy ? app.t('scan.running') : app.t('scan.start')}
    </button>
    {#if busy && app.phase}
      <span>{app.t(`scan.phase.${app.phase}`)}</span>
    {/if}
    {#if busy && app.startedAt}
      <span class="muted">{app.t('scan.elapsed', minSec(elapsedSecs(app.startedAt, nowMs)))}</span>
    {/if}
    {#if app.otherProcess && !app.scanning}
      <span class="muted">{app.t('scan.other_process')}</span>
    {/if}
  </section>

  {#if app.closeBlocked}
    <p class="notice" role="alert">{app.t('scan.close_blocked')}</p>
  {/if}
  {#if busy && app.lines.length > 0}
    <pre class="log">{app.lines.slice(-6).join('\n')}</pre>
  {/if}

  <Tabs {tabs} selected={app.tab} label={app.t('tabs.label')} onselect={select}>
    {#if app.tab === 'results'}
      {#if app.results === null || app.results.run_id === null}
        <p class="muted">{app.t('results.none_yet')}</p>
      {:else if app.results.items.length === 0}
        <p class="muted">{app.t('results.empty')}</p>
      {:else}
        <ul class="results">
          {#each app.results.items as item (item.job_id)}
            <li>
              <div class="row">
                <span class="title">{item.title}</span>
                {#if item.is_new}<span class="badge">{app.t('results.new')}</span>{/if}
              </div>
              <div class="row muted">
                <span>{item.company}</span>
                <span>·</span>
                <span title={item.sal_net ? app.t('results.approx') : undefined}
                  >{salaryText(item) ?? app.t('results.salary_unknown')}</span
                >
                <span>·</span>
                <span>{app.t('results.score', { score: scoreText(item.score) })}</span>
                <span>·</span>
                <span>{item.site}</span>
                <button class="link" onclick={() => openJob(item.url)}>{app.t('results.open')}</button>
              </div>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
  </Tabs>
</main>

<Toasts closeLabel={app.t('app.close')} />

<style>
  header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 1rem 1.5rem;
    border-bottom: 1px solid var(--jf-border);
  }
  h1 {
    margin: 0;
    font-size: 1.4rem;
  }
  header p {
    margin: 0.2rem 0 0;
  }
  .lang {
    display: flex;
    gap: 0.25rem;
  }
  .lang button[aria-pressed='true'] {
    border-color: var(--jf-accent);
    font-weight: 600;
  }
  main {
    padding: 1rem 1.5rem 2rem;
  }
  .scan {
    display: flex;
    align-items: center;
    gap: 1rem;
    margin-bottom: 0.75rem;
  }
  .notice {
    background: var(--jf-warn-bg);
    padding: 0.6rem 0.9rem;
    border-radius: 6px;
  }
  .log {
    background: var(--jf-surface);
    padding: 0.6rem 0.9rem;
    border-radius: 6px;
    font-size: 0.85rem;
    white-space: pre-wrap;
  }
  .results {
    list-style: none;
    padding: 0;
    margin: 0;
  }
  .results li {
    padding: 0.6rem 0;
    border-bottom: 1px solid var(--jf-border);
  }
  .row {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    flex-wrap: wrap;
  }
  .title {
    font-weight: 600;
  }
  .badge {
    background: var(--jf-good-bg);
    color: var(--jf-good);
    border-radius: 4px;
    padding: 0 0.4rem;
    font-size: 0.8rem;
    font-weight: 600;
  }
  button.link {
    background: none;
    border: none;
    color: var(--jf-accent);
    padding: 0;
    text-decoration: underline;
  }
</style>
