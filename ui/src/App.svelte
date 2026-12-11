<script lang="ts">
  // The main window (spec §11): header, scan progress, tabs, toasts. State
  // lives in `lib/store.svelte.ts`; site data is shown as text only (never
  // {@html}).
  import { onMount } from 'svelte';
  import { app, TABS, type Tab } from './lib/store.svelte';
  import Tabs from './lib/Tabs.svelte';
  import Toasts from './lib/Toasts.svelte';
  import Header from './components/Header.svelte';
  import TopBar from './components/TopBar.svelte';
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

<a class="skip" href="#main">{app.t('a11y.skip')}</a>
<div class="shell">
  <TopBar />
  <Header />

  <main id="main" tabindex="-1">
    <ProgressPanel {nowMs} />
    <Stats />

    <Tabs {tabs} selected={app.tab} label={app.t('tabs.label')} onselect={select}>
      {#if app.tab === 'results'}
        <ResultsTab />
      {:else if app.tab === 'history'}
        <HistoryTab />
      {:else if app.tab === 'favourites'}
        <HistoryTab kind="favourites" />
      {:else if app.tab === 'archive'}
        <HistoryTab kind="archive" />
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
</div>

<Toasts closeLabel={app.t('app.close')} label={app.t('a11y.messages')} />

<style>
  .skip {
    position: absolute;
    left: 0.5rem;
    top: -3rem;
    background: var(--jf-accent);
    color: var(--jf-accent-fg);
    padding: 0.4rem 0.8rem;
    border-radius: 6px;
    z-index: 20;
  }
  .skip:focus {
    top: 0.5rem;
  }
  main:focus {
    outline: none;
  }
  main {
    padding: 1rem 1.5rem 0;
  }
  /* Tall windows: a fixed column where only the tab panel scrolls (see app.css). */
  @media (min-height: 700px) {
    .shell {
      height: 100%;
      display: flex;
      flex-direction: column;
    }
    main {
      flex: 1;
      min-height: 0;
      display: flex;
      flex-direction: column;
    }
  }
</style>
