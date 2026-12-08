<script lang="ts">
  // Results (spec §11.4.1): latest completed run, filter, New / History.
  import { api } from '../lib/api';
  import { filterItems, splitNew } from '../lib/jobs';
  import { toast } from '../lib/toast-store.svelte';
  import { app } from '../lib/store.svelte';
  import { dateTimeText } from '../lib/summary';
  import JobCard from './JobCard.svelte';
  import Paged from '../lib/Paged.svelte';
  import type { ResultItem } from '../lib/bindings/ResultItem';

  let query = $state('');

  const items = $derived(filterItems(app.results?.items ?? [], query));
  const parts = $derived(splitNew(items));
  /** Export the run's results (spec §10, optional). */
  async function exportAs(format: 'csv' | 'json'): Promise<void> {
    try {
      const path = await api.exportView(format, app.results?.run_id ?? null);
      toast(app.t('results.exported', { path }));
    } catch (e) {
      app.fail(e);
    }
  }

  /** "Show more" button text. */
  const moreLabel = (n: number, left: number): string =>
    app.t('results.show_more', { n: String(n), left: String(left) });
  /** Key of a job row. */
  const jobKey = (item: ResultItem): string => item.job_id;

  const run = $derived(app.summary?.runs.find((r) => r.id === app.results?.run_id) ?? null);
</script>

{#if app.profileEmpty}
  <div class="empty-profile">
    {#if app.cvState === 'uploaded'}
      <p>{app.t('results.cv_not_applied')}</p>
      <button type="button" class="primary" onclick={() => (app.tab = 'profile')}>{app.t('results.to_apply')}</button>
    {:else}
      <p>{app.t('results.empty_profile')}</p>
      <button type="button" class="primary" onclick={() => (app.tab = 'profile')}>{app.t('results.to_profile')}</button>
    {/if}
  </div>
{/if}

{#if app.results === null || app.results.run_id === null}
  <p class="muted">{app.t('results.none_yet')}</p>
{:else}
  <div class="bar">
    <label>
      <span class="visually-hidden">{app.t('results.filter')}</span>
      <input type="search" bind:value={query} placeholder={app.t('results.filter_hint')} />
    </label>
    {#if run}
      <span class="muted">{app.t('results.heading', { date: dateTimeText(run.started) })}</span>
    {/if}
    <span class="export">
      <button type="button" class="secondary" onclick={() => exportAs('csv')}>{app.t('results.export_csv')}</button>
      <button type="button" class="secondary" onclick={() => exportAs('json')}>{app.t('results.export_json')}</button>
    </span>
  </div>

  <section aria-labelledby="new-h">
    <h2 id="new-h">
      <span aria-hidden="true">🆕</span>
      {app.t('results.new_section', { n: String(parts.fresh.length) })}
    </h2>
    {#if parts.fresh.length === 0}
      <p class="muted">{app.t('results.new_empty')}</p>
    {:else}
      <Paged items={parts.fresh} key={jobKey} {moreLabel}>
        {#snippet row(item: ResultItem)}
          <JobCard {item} portalNames={app.portalNames} />
        {/snippet}
      </Paged>
    {/if}
  </section>

  <section aria-labelledby="hist-h">
    <h2 id="hist-h">
      <span aria-hidden="true">🕘</span>
      {app.t('results.history_section', { n: String(parts.seen.length) })}
    </h2>
    {#if parts.seen.length === 0}
      <p class="muted">{app.t('results.history_empty')}</p>
    {:else}
      <Paged items={parts.seen} key={jobKey} {moreLabel}>
        {#snippet row(item: ResultItem)}
          <JobCard {item} portalNames={app.portalNames} />
        {/snippet}
      </Paged>
    {/if}
  </section>
{/if}

<style>
  .empty-profile {
    background: var(--jf-warn-bg);
    border-radius: 6px;
    padding: 0.8rem 1rem;
    margin-bottom: 1rem;
    display: flex;
    gap: 1rem;
    align-items: center;
    justify-content: space-between;
  }
  .empty-profile p {
    margin: 0;
  }
  /* Filter + export stay visible while the job list scrolls (the tab panel is the scroll area). */
  .bar {
    display: flex;
    gap: 1rem;
    align-items: center;
    flex-wrap: wrap;
    position: sticky;
    top: -1rem; /* flush with the panel's edge, over its 1rem padding */
    z-index: 2;
    background: var(--jf-bg);
    padding: 0.6rem 0;
    border-bottom: 1px solid var(--jf-border);
  }
  input[type='search'] {
    min-width: 18rem;
    background: var(--jf-bg);
    border: 1px solid var(--jf-border);
    border-radius: 6px;
    padding: 0.4rem 0.55rem;
  }
  .export {
    margin-left: auto;
    display: flex;
    gap: 0.4rem;
  }
  h2 {
    font-size: 1.05rem;
    margin: 1.2rem 0 0.2rem;
  }
</style>
