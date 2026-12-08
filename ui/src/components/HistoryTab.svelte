<script lang="ts">
  // Full history (spec §11.4.2): every job that ever passed, latest result.
  import { onMount } from 'svelte';
  import { filterItems } from '../lib/jobs';
  import { app } from '../lib/store.svelte';
  import JobCard from './JobCard.svelte';

  let query = $state('');

  // Loaded on first visit, however the tab was opened (click, menu, ⌘2).
  onMount(() => {
    if (app.history === null) void app.loadHistory();
  });

  const rows = $derived((app.history ?? []).filter((h) => filterItems([h.item], query).length > 0));
</script>

<h2 class="visually-hidden">{app.t('tabs.history')}</h2>

{#if app.history === null}
  <p class="muted">{app.t('history.loading')}</p>
{:else if app.history.length === 0}
  <p class="muted">{app.t('history.empty')}</p>
{:else}
  <label>
    <span class="visually-hidden">{app.t('results.filter')}</span>
    <input type="search" bind:value={query} placeholder={app.t('results.filter_hint')} />
  </label>
  <p class="muted">{app.t('history.count', { n: String(rows.length) })}</p>
  {#each rows as h (h.item.job_id)}
    <JobCard
      item={h.item}
      portalNames={app.portalNames}
      extra={`${app.t('history.matched', { n: String(h.times_matched) })} · ${app.t(h.in_latest ? 'history.present' : 'history.gone')}`}
    />
  {/each}
{/if}

<style>
  input[type='search'] {
    min-width: 18rem;
    background: var(--jf-bg);
    border: 1px solid var(--jf-border);
    border-radius: 6px;
    padding: 0.4rem 0.55rem;
  }
</style>
