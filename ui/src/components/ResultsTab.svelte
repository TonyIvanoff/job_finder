<script lang="ts">
  // Results (spec §11.4.1): only the job ads new in the latest completed run; older ones live in Full history.
  import { api } from '../lib/api';
  import { filterItems, splitNew } from '../lib/jobs';
  import { toast } from '../lib/toast-store.svelte';
  import { app } from '../lib/store.svelte';
  import { dateTimeText } from '../lib/summary';
  import JobCard from './JobCard.svelte';
  import Paged from '../lib/Paged.svelte';
  import type { ResultItem } from '../lib/bindings/ResultItem';

  let query = $state('');

  /** New jobs of the run, before the filter. */
  const fresh = $derived(splitNew(app.results?.items ?? []).fresh);
  const shown = $derived(filterItems(fresh, query));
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
      {app.t('results.new_section', { n: String(shown.length) })}
    </h2>
    {#if fresh.length === 0}
      <div class="none">
        <p>{app.t('results.new_empty')}</p>
        <button type="button" class="secondary" onclick={() => (app.tab = 'history')}>
          {app.t('results.to_history')}
        </button>
      </div>
    {:else if shown.length === 0}
      <p class="muted">{app.t('results.new_filtered_empty')}</p>
    {:else}
      <Paged items={shown} key={jobKey} {moreLabel}>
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
  .none {
    display: flex;
    gap: 1rem;
    align-items: center;
    flex-wrap: wrap;
  }
  .none p {
    margin: 0;
  }
  h2 {
    font-size: 1.05rem;
    margin: 1.2rem 0 0.2rem;
  }
</style>
