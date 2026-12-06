<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';

  /** Mirrors the Rust `AppInfo` (ts-rs bindings replace this in Phase 8). */
  type AppInfo = {
    name: string;
    version: string;
    identifier: string;
    os: string;
    dataDirOverride: string | null;
  };

  let info = $state<AppInfo | null>(null);
  let error = $state<string | null>(null);

  onMount(async () => {
    try {
      info = await invoke<AppInfo>('app_info');
    } catch (e) {
      // Outside the Tauri shell (e.g. vitest/jsdom) invoke rejects; that is fine.
      error = String(e);
    }
  });
</script>

<main>
  <h1>{info?.name ?? 'JobFinder'}</h1>
  <p class="subtitle">job search: Lithuania + remote in Europe</p>

  {#if info}
    <p class="meta">
      v{info.version} · {info.identifier} · {info.os}
      {#if info.dataDirOverride}
        <br />
        data folder overridden via env: {info.dataDirOverride}
      {/if}
    </p>
  {/if}

  {#if error}
    <p class="error">invoke failed: {error}</p>
  {/if}

  <p class="placeholder">
    Phase 0 skeleton — one window, one command, plugins wired. The real UI (header, stats, tabs) arrives in Phase 9.
  </p>
</main>
