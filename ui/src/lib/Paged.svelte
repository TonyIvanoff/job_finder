<script lang="ts" generics="T">
  // A long list drawn one page at a time (D60): the first PAGE rows, then a
  // "Show more" button. Starts over when the list changes (new filter or data).
  import type { Snippet } from 'svelte';
  import { moreCount, PAGE } from './jobs';

  let {
    items,
    key,
    row,
    moreLabel,
  }: {
    /** Every row (already filtered). */
    items: T[];
    /** Stable key of a row. */
    key: (item: T) => string;
    /** Draws one row. */
    row: Snippet<[T]>;
    /** Button text for `n` more of `left` hidden rows. */
    moreLabel: (n: number, left: number) => string;
  } = $props();

  /** Rows drawn now. */
  let limit = $state(PAGE);

  $effect(() => {
    void items;
    limit = PAGE;
  });

  const next = $derived(moreCount(items.length, limit));
</script>

{#each items.slice(0, limit) as item (key(item))}
  {@render row(item)}
{/each}
{#if next > 0}
  <button type="button" class="secondary more" onclick={() => (limit += PAGE)}>
    {moreLabel(next, items.length - limit)}
  </button>
{/if}

<style>
  .more {
    display: block;
    margin: 1rem auto;
  }
</style>
