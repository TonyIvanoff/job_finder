<script lang="ts">
  // Full history (spec §11.4.2): every job that ever passed, latest result.
  import { onMount } from 'svelte';
  import { filterItems } from '../lib/jobs';
  import { app } from '../lib/store.svelte';
  import JobCard from './JobCard.svelte';
  import Paged from '../lib/Paged.svelte';
  import type { HistoryItem } from '../lib/bindings/HistoryItem';

  let query = $state('');

  // Loaded on first visit, however the tab was opened (click, menu, ⌘2).
  onMount(() => {
    if (app.history === null) void app.loadHistory();
  });

  /** "Show more" button text. */
  const moreLabel = (n: number, left: number): string =>
    app.t('results.show_more', { n: String(n), left: String(left) });
  /** Key of a history row. */
  const rowKey = (h: HistoryItem): string => h.item.job_id;

  const rows = $derived((app.history ?? []).filter((h) => filterItems([h.item], query).length > 0));
</script>

<h2 class="visually-hidden">{app.t('tabs.history')}</h2>

{#if app.history === null}
  <p class="muted">{app.t('history.loading')}</p>
{:else if app.history.length === 0}
  <p class="muted">{app.t('history.empty')}</p>
{:else}
  <div class="bar">
    <label>
      <span class="visually-hidden">{app.t('results.filter')}</span>
      <input type="search" bind:value={query} placeholder={app.t('results.filter_hint')} />
    </label>
    <span class="muted">{app.t('history.count', { n: String(rows.length) })}</span>
  </div>
  <Paged items={rows} key={rowKey} {moreLabel}>
    {#snippet row(h: HistoryItem)}
      <JobCard
        item={h.item}
        portalNames={app.portalNames}
        extra={`${app.t('history.matched', { n: String(h.times_matched) })} · ${app.t(h.in_latest ? 'history.present' : 'history.gone')}`}
      />
    {/snippet}
  </Paged>
{/if}

<style>
  /* Filter stays visible while the list scrolls (the tab panel is the scroll area, D59). */
  .bar {
    display: flex;
    gap: 1rem;
    align-items: center;
    flex-wrap: wrap;
    position: sticky;
    top: -1rem;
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
</style>
