<script lang="ts">
  // Stats cards and chart above the tabs (spec §11.2).
  import { app } from '../lib/store.svelte';
  import { cards } from '../lib/summary';
  import Chart from './Chart.svelte';

  const list = $derived(cards(app.summary));
</script>

<section class="stats" aria-label={app.t('stats.label')}>
  <ul class="cards">
    {#each list as c (c.key)}
      <li>
        <span class="value">{c.value ?? '—'}</span>
        <span class="muted">{app.t(c.key)}</span>
      </li>
    {/each}
  </ul>
  <Chart bars={app.summary?.chart ?? []} />
</section>

<style>
  .stats {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 1rem;
    margin-bottom: 1rem;
  }
  .cards {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 0.5rem;
  }
  li {
    background: var(--jf-surface);
    border: 1px solid var(--jf-border);
    border-radius: 6px;
    padding: 0.6rem 0.75rem;
    display: flex;
    flex-direction: column;
  }
  .value {
    font-size: 1.4rem;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }
  li .muted {
    font-size: 0.85rem;
  }
  @media (max-width: 900px) {
    .stats {
      grid-template-columns: 1fr;
    }
  }
</style>
