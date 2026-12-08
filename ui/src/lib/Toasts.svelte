<script lang="ts">
  // Toasts, bottom right (spec §11). Announced politely; errors assertively.
  import { dismiss, toasts } from './toast-store.svelte';

  let { closeLabel, label }: { closeLabel: string; label: string } = $props();
</script>

<!-- Live regions exist before any toast, so screen readers announce new ones. -->
<div class="toasts" role="region" aria-label={label} aria-live="polite" aria-relevant="additions">
  {#each toasts as t (t.id)}
    <div class="toast {t.kind}" role={t.kind === 'error' ? 'alert' : undefined}>
      <span>{t.text}</span>
      <button type="button" aria-label={closeLabel} onclick={() => dismiss(t.id)}>×</button>
    </div>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    right: 1rem;
    bottom: 1rem;
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
    max-width: 26rem;
    z-index: 10;
  }
  .toast {
    display: flex;
    gap: 0.75rem;
    align-items: start;
    padding: 0.7rem 0.9rem;
    border-radius: 6px;
    background: var(--jf-surface);
    border: 1px solid var(--jf-border);
    box-shadow: 0 4px 16px rgb(0 0 0 / 0.15);
  }
  .toast.error {
    border-color: var(--jf-danger);
  }
  button {
    margin-left: auto;
    border: 0;
    background: none;
    color: var(--jf-muted);
    font-size: 1.1rem;
    cursor: pointer;
  }
</style>
