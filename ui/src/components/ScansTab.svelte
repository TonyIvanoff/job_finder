<script lang="ts">
  // Scans (spec §11.4.3): the last 30 runs.
  import { runIcon } from '../lib/jobs';
  import { app } from '../lib/store.svelte';
  import { dateTimeText } from '../lib/summary';

  /** A stat of a run, or an empty cell. */
  function stat(stats: Record<string, number> | null, key: string): string {
    return stats && typeof stats[key] === 'number' ? String(stats[key]) : '';
  }

  /** Regions as tags; re-scores say so. */
  function regions(r: string): string {
    if (r === 'rescore') return app.t('scans.rescore');
    return r
      .split(',')
      .map((x) => (x === 'eu' ? '🌍 EU' : x === 'lt' ? '🇱🇹 LT' : x))
      .join(' ');
  }

  /** Status icon with its text for screen readers. */
  function status(s: string): string {
    return `${runIcon(s)} ${app.t(`scans.status_${s === 'done' || s === 'running' ? s : 'interrupted'}`)}`;
  }
</script>

<h2 class="visually-hidden">{app.t('tabs.scans')}</h2>

{#if !app.summary || app.summary.runs.length === 0}
  <p class="muted">{app.t('header.no_scans')}</p>
{:else}
  <div class="wrap">
    <table>
      <caption class="visually-hidden">{app.t('tabs.scans')}</caption>
      <thead>
        <tr>
          <th class="num">#</th>
          <th>{app.t('scans.start')}</th>
          <th>{app.t('scans.end')}</th>
          <th>{app.t('scans.regions')}</th>
          <th class="num">{app.t('scans.collected')}</th>
          <th class="num">{app.t('scans.too_old')}</th>
          <th class="num">{app.t('scans.analysed')}</th>
          <th class="num">{app.t('scans.salary')}</th>
          <th class="num">{app.t('scans.below')}</th>
          <th class="num">{app.t('scans.matches')}</th>
          <th class="num">{app.t('scans.new')}</th>
          <th>{app.t('scans.status')}</th>
        </tr>
      </thead>
      <tbody>
        {#each app.summary.runs.slice(0, 30) as r (r.id)}
          <tr>
            <td class="num">{r.id}</td>
            <td>{dateTimeText(r.started)}</td>
            <td>{r.finished ? dateTimeText(r.finished) : ''}</td>
            <td>{regions(r.regions)}</td>
            <td class="num">{stat(r.stats, 'raw')}</td>
            <td class="num">{stat(r.stats, 'cut_age')}</td>
            <td class="num">{stat(r.stats, 'analyzed_full')}</td>
            <td class="num">{stat(r.stats, 'cut_salary')}</td>
            <td class="num">{stat(r.stats, 'cut_score')}</td>
            <td class="num">{stat(r.stats, 'shown')}</td>
            <td class="num">{stat(r.stats, 'new')}</td>
            <td>{status(r.status)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}

<style>
  .wrap {
    overflow-x: auto;
  }
  td,
  th {
    white-space: nowrap;
    font-size: 0.9rem;
  }
</style>
