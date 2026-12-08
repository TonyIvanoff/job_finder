<script lang="ts">
  // The main window (spec §11): header, scan progress, tabs, toasts. State
  // lives in `lib/store.svelte.ts`; site data is shown as text only (never
  // {@html}).
  import { onMount } from 'svelte';
  import { app, TABS, type Tab } from './lib/store.svelte';
  import Tabs from './lib/Tabs.svelte';
  import Toasts from './lib/Toasts.svelte';
  import Header from './components/Header.svelte';
  import ProgressPanel from './components/ProgressPanel.svelte';
  import Stats from './components/Stats.svelte';
  import ResultsTab from './components/ResultsTab.svelte';
  import HistoryTab from './components/HistoryTab.svelte';
  import ScansTab from './components/ScansTab.svelte';
  import SourcesTab from './components/SourcesTab.svelte';
  import ProfileTab from './components/ProfileTab.svelte';
  import SettingsTab from './components/SettingsTab.svelte';

  /** Now, ticking every second for the elapsed time. */
  let nowMs = $state(Date.now());

  const tabs = $derived(TABS.map((id) => ({ id, label: app.t(`tabs.${id}`) })));

  onMount(() => {
    const tick = setInterval(() => (nowMs = Date.now()), 1000);
    let stop: (() => void) | undefined;
    void app.start().then((s) => (stop = s));
    return () => {
      clearInterval(tick);
      stop?.();
    };
  });

  /** Choose a tab. */
  function select(id: string): void {
    app.tab = id as Tab;
  }
</script>

<Header />

<main>
  <ProgressPanel {nowMs} />
  <Stats />

  <Tabs {tabs} selected={app.tab} label={app.t('tabs.label')} onselect={select}>
    {#if app.tab === 'results'}
      <ResultsTab />
    {:else if app.tab === 'history'}
      <HistoryTab />
    {:else if app.tab === 'scans'}
      <ScansTab />
    {:else if app.tab === 'sources'}
      <SourcesTab />
    {:else if app.tab === 'profile'}
      <ProfileTab />
    {:else}
      <SettingsTab />
    {/if}
  </Tabs>
</main>

<Toasts closeLabel={app.t('app.close')} />

<style>
  main {
    padding: 1rem 1.5rem 2rem;
  }
</style>
