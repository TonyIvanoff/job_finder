<script lang="ts">
  // One job (spec §11.4 "Job card"). Every field is site data: text only. The action row holds the user's
  // own marks (favourite, applied / rejected) and Apply (the ad's apply link, else the ad; D63).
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

  /** Open the application page (or the ad when the source named none). */
  function apply(): void {
    api.open('url', item.apply_url || item.url).catch(app.fail);
  }

  /** Whether the ad has its own application link. */
  const ownApplyLink = $derived(item.apply_url !== '' && item.apply_url !== item.url);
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
    <div class="actions">
      <button
        type="button"
        class="mark fav"
        class:on={item.favourite}
        aria-label={app.t(item.favourite ? 'card.favourite_remove' : 'card.favourite_add')}
        title={app.t(item.favourite ? 'card.favourite_remove' : 'card.favourite_add')}
        onclick={() => app.toggleFavourite(item)}><span aria-hidden="true">{item.favourite ? '★' : '☆'}</span></button
      >
      <span class="status" role="group" aria-label={app.t('card.status_label')}>
        <button
          type="button"
          class="mark applied"
          aria-pressed={item.status === 'applied'}
          onclick={() => app.toggleStatus(item, 'applied')}
          ><span aria-hidden="true">{item.status === 'applied' ? '✓ ' : ''}</span>{app.t('card.applied')}</button
        >
        <button
          type="button"
          class="mark rejected"
          aria-pressed={item.status === 'rejected'}
          onclick={() => app.toggleStatus(item, 'rejected')}
          ><span aria-hidden="true">{item.status === 'rejected' ? '✗ ' : ''}</span>{app.t('card.rejected')}</button
        >
      </span>
      <button
        type="button"
        class="primary apply"
        title={app.t(ownApplyLink ? 'card.apply_hint' : 'card.apply_hint_ad')}
        onclick={apply}>{app.t('card.apply')} <span aria-hidden="true">↗</span></button
      >
    </div>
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
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.4rem;
    margin-top: 0.5rem;
  }
  .status {
    display: inline-flex;
    gap: 0.4rem;
  }
  .mark {
    background: var(--jf-surface);
    border: 1px solid var(--jf-border);
    border-radius: 6px;
    padding: 0.2rem 0.65rem;
    font-size: 0.85rem;
  }
  .fav {
    font-size: 1rem;
    line-height: 1.2;
    padding: 0.1rem 0.5rem;
  }
  .fav.on {
    background: var(--jf-warn-bg);
    border-color: transparent;
  }
  .applied[aria-pressed='true'] {
    background: var(--jf-good-bg);
    color: var(--jf-good);
    border-color: transparent;
    font-weight: 600;
  }
  .rejected[aria-pressed='true'] {
    background: var(--jf-danger-bg);
    color: var(--jf-danger);
    border-color: transparent;
    font-weight: 600;
  }
  .apply {
    padding: 0.25rem 0.8rem;
    font-size: 0.85rem;
    margin-left: auto;
  }
</style>
