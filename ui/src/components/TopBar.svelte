<script lang="ts">
  // Top bar (user request, D62): the interface scale slider, 85–125 %. The page's root font size follows the
  // slider live (every size below is in rem); this bar uses px only, so it never moves or resizes. The value is
  // saved when the pointer or key is released (WebKit fires `change` on every drag step).
  import { app } from '../lib/store.svelte';
  import { SCALE_MAX, SCALE_MIN, SCALE_STEP } from '../lib/scale';

  /** The slider's value while it is being moved; null = the saved scale. */
  let moving = $state<number | null>(null);
  /** A pointer is holding the slider. */
  let dragging = false;
  const value = $derived(moving ?? app.scale);

  // Scale the page (root font size, app.css) to the shown value, live while moving.
  $effect(() => {
    document.documentElement.style.setProperty('--ui-scale', String(value / 100));
  });

  /** Live value while moving. */
  function onInput(e: Event): void {
    moving = Number((e.currentTarget as HTMLInputElement).value);
  }

  /** Save the moved value, if it changed. */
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
  <!-- Always present (hidden at 100 %) so the slider never shifts. -->
  <button
    type="button"
    class="secondary reset"
    style:visibility={value === 100 ? 'hidden' : 'visible'}
    onclick={() => app.chooseScale(100)}
  >
    {app.t('scale.reset')}
  </button>
</section>

<style>
  /* px only: the bar must not follow the interface scale. */
  .topbar {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 9px;
    height: 34px;
    padding: 0 24px;
    border-bottom: 1px solid var(--jf-border);
    background: var(--jf-surface);
    font-size: 13px;
    line-height: 1;
    flex-shrink: 0;
  }
  input[type='range'] {
    width: 150px;
    margin: 0;
    accent-color: var(--jf-accent);
  }
  .value {
    width: 40px;
    font-variant-numeric: tabular-nums;
  }
  .reset {
    padding: 3px 8px;
    font-size: 12px;
  }
</style>
