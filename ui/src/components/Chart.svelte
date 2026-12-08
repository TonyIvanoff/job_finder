<script lang="ts">
  // Bar chart of the last 20 completed scans (spec §11.2): shown (light) with
  // new (dark) overlaid, date labels, tooltips, and a table alternative.
  import type { ChartBar } from '../lib/bindings/ChartBar';
  import { app } from '../lib/store.svelte';
  import { chartGeometry, dateTimeText } from '../lib/summary';

  let { bars }: { bars: ChartBar[] } = $props();

  /** Drawing size (viewBox units). */
  const W = 600;
  const H = 120;
  /** Room for labels under the bars. */
  const LABEL = 18;

  const geom = $derived(chartGeometry(bars, W, H));

  /** Tooltip / table text of one bar. */
  function tip(b: ChartBar): string {
    return app.t('chart.tooltip', { date: dateTimeText(b.started), shown: String(b.shown), new: String(b.new) });
  }
</script>

<figure>
  <figcaption>{app.t('chart.title')}</figcaption>
  {#if bars.length === 0}
    <p class="muted">{app.t('chart.empty')}</p>
  {:else}
    <svg viewBox="0 0 {W} {H + LABEL}" role="img" aria-label={app.t('chart.title')}>
      {#each geom as g (g.bar.run_id)}
        <g>
          <title>{tip(g.bar)}</title>
          <rect class="shown" x={g.x} y={H - g.shownH} width={g.width} height={g.shownH} />
          <rect class="new" x={g.x} y={H - g.newH} width={g.width} height={g.newH} />
          <text x={g.x + g.width / 2} y={H + 13} text-anchor="middle">{g.label}</text>
        </g>
      {/each}
    </svg>
    <p class="legend">
      <span class="key shown"></span>{app.t('chart.shown')}
      <span class="key new"></span>{app.t('chart.new')}
    </p>
    <details>
      <summary>{app.t('chart.as_table')}</summary>
      <table>
        <thead>
          <tr>
            <th>{app.t('chart.date')}</th>
            <th class="num">{app.t('chart.shown')}</th>
            <th class="num">{app.t('chart.new')}</th>
          </tr>
        </thead>
        <tbody>
          {#each bars as b (b.run_id)}
            <tr>
              <td>{dateTimeText(b.started)}</td>
              <td class="num">{b.shown}</td>
              <td class="num">{b.new}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </details>
  {/if}
</figure>

<style>
  figure {
    margin: 0;
  }
  figcaption {
    font-weight: 600;
    margin-bottom: 0.4rem;
  }
  svg {
    width: 100%;
    height: auto;
    max-height: 170px;
  }
  rect.shown {
    fill: var(--jf-bar);
  }
  rect.new {
    fill: var(--jf-bar-strong);
  }
  text {
    fill: var(--jf-muted);
    font-size: 10px;
  }
  .legend {
    display: flex;
    gap: 0.4rem;
    align-items: center;
    font-size: 0.85rem;
    margin: 0.2rem 0;
  }
  .key {
    display: inline-block;
    width: 0.8rem;
    height: 0.8rem;
    border-radius: 2px;
    margin-left: 0.6rem;
  }
  .key.shown {
    background: var(--jf-bar);
  }
  .key.new {
    background: var(--jf-bar-strong);
  }
  details {
    font-size: 0.9rem;
  }
</style>
