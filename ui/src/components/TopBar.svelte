<script lang="ts">
  // Top bar (user request, D62): the interface scale slider, 85–125 %. The window zooms (Rust) only when the
  // pointer or key is released: WebKit fires `change` on every step while dragging, and zooming mid-drag moves
  // the slider under the pointer, so the value jumped back and forth.
  import { app } from '../lib/store.svelte';
  import { SCALE_MAX, SCALE_MIN, SCALE_STEP } from '../lib/scale';

  /** The slider's value while it is being moved; null = show the saved scale. */
  let moving = $state<number | null>(null);
  /** A pointer is holding the slider. */
  let dragging = false;
  const value = $derived(moving ?? app.scale);

  /** Live value while moving (shown, not applied). */
  function onInput(e: Event): void {
    moving = Number((e.currentTarget as HTMLInputElement).value);
  }

  /** Save and zoom to the moved value, if it changed. */
  async function commit(): Promise<void> {
    const v = moving;
    if (v === null) return;
    if (v !== app.scale) await app.chooseScale(v);
    moving = null;
  }

  /** Pointer released anywhere (it may have left the slider while dragging). */
  function onPointerUp(): void {
    if (!dragging) return;
    dragging = false;
    void commit();
  }
</script>

<svelte:window onpointerup={onPointerUp} onpointercancel={onPointerUp} />

<section class="topbar" aria-label={app.t('scale.label')}>
  <label for="ui-scale">{app.t('scale.label')}</label>
  <input
    id="ui-scale"
    type="range"
    min={SCALE_MIN}
    max={SCALE_MAX}
    step={SCALE_STEP}
    {value}
    aria-valuetext={`${value}%`}
    oninput={onInput}
    onpointerdown={() => (dragging = true)}
    onkeyup={() => void commit()}
  />
  <!-- The slider announces the value itself (aria-valuetext); a second live element would repeat it. -->
  <span class="value" aria-hidden="true">{value}%</span>
  {#if value !== 100}
    <button type="button" class="secondary small" onclick={() => app.chooseScale(100)}>
      {app.t('scale.reset')}
    </button>
  {/if}
</section>

<style>
  .topbar {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 0.6rem;
    padding: 0.3rem 1.5rem;
    border-bottom: 1px solid var(--jf-border);
    background: var(--jf-surface);
    font-size: 0.85rem;
  }
  input[type='range'] {
    width: 9rem;
    accent-color: var(--jf-accent);
  }
  .value {
    min-width: 3.2em;
    font-variant-numeric: tabular-nums;
  }
  .small {
    padding: 0.15rem 0.5rem;
    font-size: 0.8rem;
  }
</style>
