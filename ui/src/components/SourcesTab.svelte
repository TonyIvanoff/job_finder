<script lang="ts">
  // Sources (spec §11.4.4): per-source status of the last run; ★ own
  // portals; a warning for sources with 0 results several scans in a row.
  import { siteLabel, sourceRows, sourceStatus } from '../lib/jobs';
  import { app } from '../lib/store.svelte';
  import { dateTimeText } from '../lib/summary';

  const rows = $derived(sourceRows(app.summary?.sources ?? []));
  const zero = $derived(new Set(app.summary?.zero_sources ?? []));
</script>

<h2 class="visually-hidden">{app.t('tabs.sources')}</h2>
<p class="muted">{app.t('sources.gentle')}</p>

{#if rows.length === 0}
  <p class="muted">{app.t('header.no_scans')}</p>
{:else}
  <table>
    <caption class="visually-hidden">{app.t('tabs.sources')}</caption>
    <thead>
      <tr>
        <th>{app.t('sources.name')}</th>
        <th class="num">{app.t('sources.found')}</th>
        <th class="num">{app.t('sources.requests')}</th>
        <th>{app.t('sources.status')}</th>
        <th class="num">{app.t('sources.queued')}</th>
      </tr>
    </thead>
    <tbody>
      {#each rows as s (s.source)}
        <tr>
          <td>
            {siteLabel(s.source, app.portalNames)}
            {#if zero.has(s.source)}
              <span class="warn">⚠ {app.t('sources.zero_warning')}</span>
            {/if}
          </td>
          <td class="num">{s.found}</td>
          <td class="num">{s.requests}</td>
          <td>{sourceStatus(s, app.t, dateTimeText)}</td>
          <td class="num">{s.queued}</td>
        </tr>
      {/each}
    </tbody>
  </table>
{/if}

<style>
  .warn {
    display: inline-block;
    margin-left: 0.5rem;
    background: var(--jf-warn-bg);
    border-radius: 4px;
    padding: 0 0.4rem;
    font-size: 0.85rem;
  }
</style>
