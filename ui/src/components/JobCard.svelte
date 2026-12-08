<script lang="ts">
  // One job (spec §11.4 "Job card"). Every field is site data: text only.
  import { api } from '../lib/api';
  import type { ResultItem } from '../lib/bindings/ResultItem';
  import { salaryText } from '../lib/format';
  import { dec2, flagText, groupText, placeText, regionText, siteLabel } from '../lib/jobs';
  import { app } from '../lib/store.svelte';
  import { dateTimeText } from '../lib/summary';

  interface Props {
    item: ResultItem;
    portalNames?: Record<string, string>;
    /** Extra line (Full history: matched N times, present / gone). */
    extra?: string;
  }
  let { item, portalNames = {}, extra }: Props = $props();

  const a = $derived(item.analysis);
  const salary = $derived(salaryText(item));
  /** Location and details without repeats. */
  const place = $derived(placeText(item.geo, item.details));

  /** Open the posting in the default browser (checked in Rust). */
  function open(): void {
    api.open('url', item.url).catch(app.fail);
  }
</script>

<article class="card">
  <div class="score">
    <strong><span class="visually-hidden">{app.t('card.score_label')} </span>{dec2(item.score)}</strong>
    <span class="bar" aria-hidden="true"><span style:width="{Math.round(item.score * 100)}%"></span></span>
    <span class="muted">{app.t('card.fit', { fit: dec2(item.fit) })}</span>
  </div>
  <div class="body">
    <h3>
      <button type="button" class="title" onclick={open}>{item.title}</button>
      {#if item.is_new}<span class="badge">{app.t('card.new')}</span>{/if}
    </h3>
    <p class="meta">
      <span>{item.company}</span> · <span>{regionText(item.region, app.t)}</span> ·
      <span>{siteLabel(item.site, portalNames)}</span>
      {#if place}
        · <span>{place}</span>
      {/if}
    </p>
    <p class="meta muted">
      {app.t('card.seen', { first: dateTimeText(item.first_seen), last: dateTimeText(item.last_seen) })}
      {#if extra}· {extra}{/if}
    </p>
    <p class="meta muted">
      {app.t('card.parts', { role: dec2(a.role), skills: dec2(a.skills), lang: dec2(a.lang), sen: dec2(a.sen) })}
    </p>
    <ul class="tags">
      {#each Object.entries(a.matched) as [group, terms] (group)}
        <li class="tag good" title={terms.join(', ')}>
          <span aria-hidden="true">✓</span><span class="visually-hidden">{app.t('a11y.matched')}</span>
          {groupText(group, app.t)}<span class="visually-hidden">: {terms.join(', ')}</span>
        </li>
      {/each}
      {#each a.missing as group (group)}
        <li class="tag">
          <span aria-hidden="true">✗</span><span class="visually-hidden">{app.t('a11y.missing')}</span>
          {groupText(group, app.t)}
        </li>
      {/each}
      {#each a.flags as flag (flag)}
        <li class="tag warn">
          <span aria-hidden="true">⚠</span><span class="visually-hidden">{app.t('a11y.warning')}</span>
          {flagText(flag, app.t)}
        </li>
      {/each}
      {#each a.custom as skill (skill)}
        <li class="tag good">
          <span aria-hidden="true">★</span><span class="visually-hidden">{app.t('a11y.own_skill')}</span>
          {skill}
        </li>
      {/each}
    </ul>
    <p class="meta">
      {#if salary}
        <span title={item.sal_net ? app.t('results.approx') : undefined}>{salary}</span>
        <span class="muted">{app.t('card.per_month')}</span>
      {:else}
        <span class="muted">{app.t('results.salary_unknown')}</span>
      {/if}
    </p>
  </div>
</article>

<style>
  .card {
    display: grid;
    grid-template-columns: 6.5rem 1fr;
    gap: 1rem;
    padding: 0.8rem 0;
    border-bottom: 1px solid var(--jf-border);
  }
  .score {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    font-variant-numeric: tabular-nums;
  }
  .score strong {
    font-size: 1.3rem;
  }
  .score .muted {
    font-size: 0.85rem;
  }
  .bar {
    display: block;
    height: 6px;
    border-radius: 3px;
    background: var(--jf-border);
    overflow: hidden;
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--jf-accent);
  }
  h3 {
    margin: 0;
    font-size: 1.05rem;
    display: flex;
    gap: 0.5rem;
    align-items: baseline;
    flex-wrap: wrap;
  }
  .title {
    border: 0;
    background: none;
    padding: 0;
    color: var(--jf-accent);
    font-weight: 600;
    text-align: left;
    text-decoration: underline;
  }
  .badge {
    background: var(--jf-good-bg);
    color: var(--jf-good);
    border-radius: 4px;
    padding: 0 0.4rem;
    font-size: 0.8rem;
    font-weight: 600;
  }
  .meta {
    margin: 0.2rem 0 0;
    font-size: 0.9rem;
  }
  .tags {
    list-style: none;
    padding: 0;
    margin: 0.4rem 0 0;
    display: flex;
    flex-wrap: wrap;
    gap: 0.3rem;
  }
  .tag {
    font-size: 0.8rem;
    border: 1px solid var(--jf-border);
    border-radius: 4px;
    padding: 0 0.4rem;
  }
  .tag.good {
    background: var(--jf-good-bg);
    color: var(--jf-good);
    border-color: transparent;
  }
  .tag.warn {
    background: var(--jf-warn-bg);
    border-color: transparent;
  }
</style>
