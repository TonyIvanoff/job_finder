<script lang="ts">
  // Scan progress (spec §11.3): spinner, phase, elapsed time, live log; the
  // close-blocked banner and the "scan in another process" state.
  import { elapsedSecs, minSec } from '../lib/format';
  import { app } from '../lib/store.svelte';

  let { nowMs }: { nowMs: number } = $props();
  const busy = $derived(app.scanning || app.otherProcess);
</script>

{#if app.closeBlocked && busy}
  <p class="banner" role="alert">{app.t('scan.close_blocked')}</p>
{/if}

{#if busy}
  <section class="progress" aria-label={app.t('scan.progress')}>
    <div class="line" aria-live="polite">
      <span class="spinner" aria-hidden="true"></span>
      <strong>{app.phase ? app.t(`scan.phase.${app.phase}`) : app.t('scan.running')}</strong>
      {#if app.startedAt}
        <span class="muted">{app.t('scan.elapsed', minSec(elapsedSecs(app.startedAt, nowMs)))}</span>
      {/if}
    </div>
    {#if app.otherProcess && !app.scanning}
      <p class="muted">{app.t('scan.other_process')}</p>
    {/if}
    {#if app.lines.length > 0}
      <pre class="log" aria-label={app.t('scan.log')}>{app.lines.join('\n')}</pre>
    {/if}
  </section>
{/if}

<style>
  .banner {
    background: var(--jf-warn-bg);
    padding: 0.6rem 0.9rem;
    border-radius: 6px;
    margin: 0 0 0.75rem;
  }
  .progress {
    background: var(--jf-surface);
    border: 1px solid var(--jf-border);
    border-radius: 6px;
    padding: 0.75rem 0.9rem;
    margin-bottom: 1rem;
  }
  .line {
    display: flex;
    gap: 0.75rem;
    align-items: center;
  }
  p {
    margin: 0.4rem 0 0;
  }
  .spinner {
    width: 1rem;
    height: 1rem;
    border: 2px solid var(--jf-border);
    border-top-color: var(--jf-accent);
    border-radius: 50%;
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .spinner {
      animation: none;
    }
  }
  .log {
    margin: 0.6rem 0 0;
    max-height: 12rem;
    overflow-y: auto;
    font-size: 0.82rem;
    white-space: pre-wrap;
  }
</style>
