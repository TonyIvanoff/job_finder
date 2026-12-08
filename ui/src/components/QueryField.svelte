<script lang="ts">
  // Query / skill input with the live preview (spec §8.1). Parsing is done
  // in Rust (D14) so the preview equals what is saved; `items` follows it.
  import { api } from '../lib/api';
  import { queryDisplay } from '../lib/jobs';
  import { app } from '../lib/store.svelte';

  interface Props {
    id: string;
    label: string;
    max: number;
    kind: 'queries' | 'skills';
    initial: string[];
    items: string[];
  }
  let { id, label, max, kind, initial, items = $bindable() }: Props = $props();

  // Seeded once from the initial value; the parent re-mounts to reset.
  // svelte-ignore state_referenced_locally
  let text = $state(queryDisplay(initial));
  let warnings = $state<string[]>([]);
  let total = $state(0);
  let timer: ReturnType<typeof setTimeout> | undefined;

  /** Re-parse the text (debounced while typing). */
  async function parse(): Promise<void> {
    try {
      const p = await api.parseQueries(text, max);
      items = p.items;
      warnings = p.warnings;
      total = p.total;
    } catch (e) {
      app.fail(e);
    }
  }

  $effect(() => {
    void text;
    clearTimeout(timer);
    timer = setTimeout(parse, 250);
    return () => clearTimeout(timer);
  });
</script>

<div class="field">
  <label for={id}>{label}</label>
  <textarea {id} rows="3" bind:value={text} aria-describedby="{id}-preview"></textarea>
  <div id="{id}-preview" class="preview" aria-live="polite">
    <p class="muted">{app.t(`query.${kind}_count`, { n: String(items.length) })}</p>
    {#if items.length > 0}
      <ul class="chips">
        {#each items as item (item)}
          <li>{item}</li>
        {/each}
      </ul>
    {/if}
    {#each warnings as w (w)}
      <p class="warn">⚠ {app.t(`query.${w}`, { max: String(max), total: String(total) })}</p>
    {/each}
    <p class="muted note">{app.t(`query.${kind}_note`)}</p>
  </div>
</div>

<style>
  .field {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    margin-bottom: 1rem;
  }
  label {
    font-weight: 600;
  }
  textarea {
    width: 100%;
  }
  .preview p {
    margin: 0.2rem 0;
    font-size: 0.88rem;
  }
  .chips {
    list-style: none;
    padding: 0;
    margin: 0.2rem 0;
    display: flex;
    flex-wrap: wrap;
    gap: 0.3rem;
  }
  .chips li {
    background: var(--jf-surface);
    border: 1px solid var(--jf-border);
    border-radius: 999px;
    padding: 0 0.6rem;
    font-size: 0.85rem;
  }
  .warn {
    background: var(--jf-warn-bg);
    border-radius: 4px;
    padding: 0.1rem 0.4rem;
  }
</style>
