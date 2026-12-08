<script lang="ts">
  // Header (spec §11.1): name, subtitle, last scan, EN/LT/RU, Scan button.
  import { LANGUAGES } from '../lib/i18n';
  import { app } from '../lib/store.svelte';
  import { dateTimeText, latestRun } from '../lib/summary';

  /** Each language's own name (read in that language). */
  const LANG_NAMES = { en: 'English', lt: 'Lietuvių', ru: 'Русский' } as const;

  const busy = $derived(app.scanning || app.otherProcess);
  const last = $derived(latestRun(app.summary));
</script>

<header>
  <div>
    <h1>JobFinder</h1>
    <p class="muted">
      {app.t('app.subtitle')}{#if app.info}&nbsp;· v{app.info.version}{/if}
    </p>
    <p class="muted last">
      {last
        ? app.t('header.last_scan', { date: dateTimeText(last.finished ?? last.started) })
        : app.t('header.no_scans')}
    </p>
  </div>
  <div class="actions">
    <div class="lang" role="group" aria-label={app.t('app.language')}>
      {#each LANGUAGES as l (l)}
        <button
          type="button"
          class="secondary"
          lang={l}
          aria-label={LANG_NAMES[l]}
          aria-pressed={app.lang === l}
          onclick={() => app.chooseLang(l)}>{l.toUpperCase()}</button
        >
      {/each}
    </div>
    <button type="button" class="primary" onclick={() => app.startScan()} disabled={busy}>
      <span aria-hidden="true">{busy ? '⏳' : '🔎'}</span>
      {busy ? app.t('scan.running') : app.t('scan.start')}
    </button>
  </div>
</header>

<style>
  header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 1rem;
    padding: 1rem 1.5rem;
    border-bottom: 1px solid var(--jf-border);
  }
  h1 {
    margin: 0;
    font-size: 1.4rem;
  }
  p {
    margin: 0.2rem 0 0;
  }
  .last {
    font-size: 0.9rem;
  }
  .actions {
    display: flex;
    gap: 1rem;
    align-items: center;
  }
  .lang {
    display: flex;
    gap: 0.25rem;
  }
  .lang button[aria-pressed='true'] {
    border-color: var(--jf-accent);
    font-weight: 600;
  }
</style>
