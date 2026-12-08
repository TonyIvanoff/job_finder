<script lang="ts">
  // The main window (spec §11): header, scan progress, tabs, toasts. State
  // lives in `lib/store.svelte.ts`; site data is shown as text only (never
  // {@html}).
  import { onMount } from 'svelte';
  import { api } from './lib/api';
  import { salaryText, scoreText } from './lib/format';
  import { app, TABS, type Tab } from './lib/store.svelte';
  import Tabs from './lib/Tabs.svelte';
  import Toasts from './lib/Toasts.svelte';
  import Header from './components/Header.svelte';
  import ProgressPanel from './components/ProgressPanel.svelte';
  import Stats from './components/Stats.svelte';

  /** Now, ticking every second for the elapsed time. */
  let nowMs = $state(Date.now());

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

<Header />

<main>
  <ProgressPanel {nowMs} />
  <Stats />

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
  main {
    padding: 1rem 1.5rem 2rem;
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
