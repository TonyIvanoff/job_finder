<script lang="ts">
  // Delete all data (spec §13): modal listing what goes, typed word gate.
  import { api } from '../lib/api';
  import type { ResetView } from '../lib/bindings/ResetView';
  import { resetEnabled } from '../lib/settings-form';
  import { app } from '../lib/store.svelte';

  let { onclose }: { onclose: () => void } = $props();

  let dialog: HTMLDialogElement | undefined = $state();
  let typed = $state('');
  let busy = $state(false);
  let result = $state<ResetView | null>(null);

  const word = $derived(app.t('reset.confirm_word'));
  const enabled = $derived(resetEnabled(typed, word) && !busy && !app.scanning && !app.otherProcess);

  /** Where focus was before the dialog (given back on close). */
  const opener = typeof document !== 'undefined' ? (document.activeElement as HTMLElement | null) : null;
  let wordInput: HTMLInputElement | undefined = $state();

  // Native modal: focus stays inside, Esc closes; start in the word field.
  $effect(() => {
    if (dialog && !dialog.open) dialog.showModal();
    wordInput?.focus();
  });

  /** Closed (button, Esc): hand focus back, then tell the parent. */
  function closed(): void {
    opener?.focus?.();
    onclose();
  }

  /** Delete everything, then reload the (now empty) app state. */
  async function confirm(): Promise<void> {
    busy = true;
    try {
      result = await api.resetAll(typed);
      app.history = null;
      app.settings = null;
      await Promise.all([app.refresh(), app.loadSettings(), app.loadPortals()]);
    } catch (e) {
      app.fail(e);
    } finally {
      busy = false;
    }
  }
</script>

<dialog bind:this={dialog} aria-labelledby="reset-h" onclose={closed}>
  <h2 id="reset-h"><span aria-hidden="true">🗑</span> {app.t('reset.title')}</h2>
  {#if result === null}
    <p>{app.t('reset.lead')}</p>
    <ul>
      {#each ['scans', 'cv', 'prefs', 'schedule', 'files'] as k (k)}
        <li>{app.t(`reset.item_${k}`)}</li>
      {/each}
    </ul>
    <p><strong>{app.t('reset.undo')}</strong></p>
    <label>
      {app.t('reset.type', { word })}
      <input bind:this={wordInput} type="text" bind:value={typed} autocomplete="off" />
    </label>
    {#if app.scanning || app.otherProcess}
      <p class="warn">{app.err('SCAN_RUNNING')}</p>
    {/if}
    <div class="actions">
      <button type="button" class="secondary" onclick={() => dialog?.close()}>{app.t('reset.cancel')}</button>
      <button type="button" class="danger" disabled={!enabled} onclick={confirm}>{app.t('reset.confirm')}</button>
    </div>
  {:else}
    <p role="status">
      {#if result.clean}
        ✅ {app.t('reset.done')}
      {:else}
        ⚠ {app.t('reset.partial')}
      {/if}
    </p>
    {#if !result.clean}
      <ul>
        {#each [...result.remaining, ...result.errors] as r (r)}<li>{r}</li>{/each}
        {#if result.schedule_left}<li>{app.t('reset.schedule_left')}</li>{/if}
      </ul>
    {/if}
    <div class="actions">
      <button type="button" class="primary" onclick={() => dialog?.close()}>{app.t('app.close')}</button>
    </div>
  {/if}
</dialog>

<style>
  dialog {
    max-width: 34rem;
    border: 1px solid var(--jf-border);
    border-radius: 8px;
    background: var(--jf-bg);
    color: var(--jf-fg);
    padding: 1.2rem 1.4rem;
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.45);
  }
  h2 {
    margin-top: 0;
    font-size: 1.15rem;
  }
  label {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 0.6rem;
    margin-top: 1rem;
  }
  .warn {
    background: var(--jf-warn-bg);
    border-radius: 4px;
    padding: 0.3rem 0.6rem;
  }
</style>
