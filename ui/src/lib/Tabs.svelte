<script lang="ts">
  // Accessible tabs (WAI-ARIA tabs pattern): one tab in the Tab order
  // (roving tabindex), ←/→ move, Home/End jump, selection follows focus.
  import type { Snippet } from 'svelte';

  interface Props {
    tabs: { id: string; label: string }[];
    selected: string;
    label: string;
    onselect: (id: string) => void;
    children: Snippet;
  }

  let { tabs, selected, label, onselect, children }: Props = $props();
  let buttons: HTMLButtonElement[] = $state([]);

  /** Select and focus the tab at `i` (wrapping). */
  function go(i: number): void {
    const n = tabs.length;
    const j = ((i % n) + n) % n;
    onselect(tabs[j].id);
    buttons[j]?.focus();
  }

  /** Arrow / Home / End handling. */
  function onkeydown(e: KeyboardEvent, i: number): void {
    const moves: Record<string, number> = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: tabs.length - 1 };
    if (e.key in moves) {
      e.preventDefault();
      go(moves[e.key]);
    }
  }
</script>

<div class="tabs">
  <div class="tablist" role="tablist" aria-label={label}>
    {#each tabs as tab, i (tab.id)}
      <button
        bind:this={buttons[i]}
        id="tab-{tab.id}"
        role="tab"
        type="button"
        aria-selected={tab.id === selected}
        aria-controls="panel-{tab.id}"
        tabindex={tab.id === selected ? 0 : -1}
        onclick={() => onselect(tab.id)}
        onkeydown={(e) => onkeydown(e, i)}>{tab.label}</button
      >
    {/each}
  </div>
  <div class="tabpanel" role="tabpanel" id="panel-{selected}" aria-labelledby="tab-{selected}" tabindex="0">
    {@render children()}
  </div>
</div>

<style>
  .tablist {
    flex: none;
    display: flex;
    gap: 0.25rem;
    border-bottom: 1px solid var(--jf-border);
    overflow-x: auto;
  }
  button {
    border: 0;
    border-bottom: 3px solid transparent;
    background: none;
    color: var(--jf-muted);
    padding: 0.6rem 0.9rem;
    font: inherit;
    cursor: pointer;
    white-space: nowrap;
  }
  button[aria-selected='true'] {
    color: var(--jf-fg);
    border-bottom-color: var(--jf-accent);
    font-weight: 600;
  }
  .tabpanel {
    padding: 1rem 0 2rem;
  }
  /* Tall windows: the panel is the only scrolling area; sticky bars inside it stick to its top. */
  @media (min-height: 700px) {
    .tabs {
      flex: 1;
      min-height: 0;
      display: flex;
      flex-direction: column;
    }
    .tabpanel {
      flex: 1;
      min-height: 0;
      overflow-y: auto;
    }
  }
  .tabpanel:focus-visible {
    outline: 2px solid var(--jf-focus);
    outline-offset: -2px;
  }
</style>
