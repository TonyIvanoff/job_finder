<script lang="ts">
  // Full history (spec §11.4.2): every job that ever passed, latest result, grouped by the scan that first
  // showed it (newest scan first, best score first inside a scan).
  import { onMount } from 'svelte';
  import { filterItems, groupByRun, moreCount, PAGE } from '../lib/jobs';
  import { app } from '../lib/store.svelte';
  import { dateTimeText } from '../lib/summary';
  import JobCard from './JobCard.svelte';
  import type { HistoryItem } from '../lib/bindings/HistoryItem';

  let query = $state('');

  // Loaded on first visit, however the tab was opened (click, menu, ⌘2).
  onMount(() => {
    if (app.history === null) void app.loadHistory();
  });

  const rows = $derived((app.history ?? []).filter((h) => filterItems([h.item], query).length > 0));

  /** Cards drawn now (D60: long lists one page at a time); starts over when the rows change. */
  let limit = $state(PAGE);
  $effect(() => {
    void rows;
    limit = PAGE;
  });

  /** Jobs per scan over all filtered rows (group headings count hidden cards too). */
  const totals = $derived(new Map(groupByRun(rows).map((g) => [g.run, g.rows.length])));
  const groups = $derived(groupByRun(rows.slice(0, limit)));
  const next = $derived(moreCount(rows.length, limit));

  /** Key of a history row. */
  const rowKey = (h: HistoryItem): string => h.item.job_id;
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
  {#each groups as g (g.run)}
    <section aria-labelledby={`run-${g.run}`}>
      <h2 id={`run-${g.run}`}>
        {app.t('history.group', { date: dateTimeText(g.started), n: String(totals.get(g.run) ?? g.rows.length) })}
      </h2>
      {#each g.rows as h (rowKey(h))}
        <JobCard
          item={h.item}
          portalNames={app.portalNames}
          extra={`${app.t('history.matched', { n: String(h.times_matched) })} · ${app.t(h.in_latest ? 'history.present' : 'history.gone')}`}
        />
      {/each}
    </section>
  {/each}
  {#if next > 0}
    <button type="button" class="secondary more" onclick={() => (limit += PAGE)}>
      {app.t('results.show_more', { n: String(next), left: String(rows.length - limit) })}
    </button>
  {/if}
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
  section h2 {
    font-size: 1.05rem;
    margin: 1.2rem 0 0.2rem;
  }
  .more {
    display: block;
    margin: 1rem auto;
  }
</style>
