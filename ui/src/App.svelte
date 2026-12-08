<script lang="ts">
  // The thin Mac slice UI (plan M4): Scan button, progress line, results
  // list, language switch. Site data is shown as text only (never {@html}).
  import { onDestroy, onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { listen, type UnlistenFn } from '@tauri-apps/api/event';
  import { LANGUAGES, setLang, t, type Lang } from './lib/i18n';
  import { elapsedSecs, errorCode, minSec, salaryText, scoreText } from './lib/format';
  import type { AppInfo } from './lib/bindings/AppInfo';
  import type { CmdError } from './lib/bindings/CmdError';
  import type { Settings } from './lib/bindings/Settings';
  import type { Finished } from './lib/bindings/Finished';
  import type { Results } from './lib/bindings/Results';
  import type { ScanEvent } from './lib/bindings/ScanEvent';
  import type { ScanState } from './lib/bindings/ScanState';

  /** Log lines kept on screen. */
  const LOG_LINES = 6;

  let lang = $state<Lang>('en');
  let info = $state<AppInfo | null>(null);
  let results = $state<Results | null>(null);
  let scanning = $state(false);
  let otherProcess = $state(false);
  let phase = $state<string | null>(null);
  let log = $state<string[]>([]);
  let message = $state<string | null>(null);
  let closeBlocked = $state(false);
  /** Start of the running scan (RFC 3339), from the polled progress. */
  let startedAt = $state<string | null>(null);
  /** Now, ticking every second while a scan runs. */
  let nowMs = $state(Date.now());

  /** Translate in the current language (re-evaluates when `lang` changes). */
  const tr = $derived.by(() => {
    setLang(lang);
    return (key: string, params: Record<string, string> = {}) => t(key, params);
  });

  /** Translate an error code, falling back to the generic message. */
  function errorText(code: string): string {
    const key = `errors.${code}`;
    const text = tr(key);
    return text === key ? tr('errors.unknown', { code }) : text;
  }

  /** Reload the latest results. */
  async function loadResults(): Promise<void> {
    try {
      results = await invoke<Results>('get_results', { runId: null });
    } catch (e) {
      message = errorText(errorCode(e));
    }
  }

  /** Refresh whether a scan runs (here or elsewhere). */
  async function pollState(): Promise<void> {
    try {
      const s = await invoke<ScanState>('get_scan_state');
      scanning = s.scanning;
      otherProcess = s.other_process;
      startedAt = s.progress?.started_at ?? null;
      // A scan in another process: show its progress from scan_state.json.
      if (otherProcess && !scanning && s.progress) {
        phase = s.progress.phase;
        log = s.progress.lines.slice(-LOG_LINES);
      } else if (!scanning) {
        phase = null;
      }
    } catch {
      // Outside the Tauri shell (tests) there is no backend.
    }
  }

  /** Start a scan. */
  async function startScan(): Promise<void> {
    message = null;
    log = [];
    phase = null;
    closeBlocked = false;
    try {
      await invoke('scan_start');
      scanning = true;
      startedAt = new Date().toISOString();
    } catch (e) {
      message = errorText(errorCode(e));
    }
  }

  /** Apply one progress event. */
  function onProgress(e: ScanEvent): void {
    if (e.kind === 'phase') {
      phase = e.value;
    } else if (e.kind === 'log') {
      log = [...log, e.value].slice(-LOG_LINES);
    }
  }

  /** The scan ended. */
  async function onFinished(f: Finished): Promise<void> {
    scanning = false;
    phase = null;
    startedAt = null;
    closeBlocked = false;
    message = f.error ? errorText(f.error.code) : tr('scan.done', { shown: String(f.shown), new: String(f.new) });
    await loadResults();
  }

  /** Open a job link (checked again in Rust). */
  async function openJob(url: string): Promise<void> {
    try {
      await invoke('open_target', { kind: 'url', url });
    } catch (e) {
      message = errorText(errorCode(e));
    }
  }

  let unlisten: UnlistenFn[] = [];
  let poll: ReturnType<typeof setInterval> | undefined;
  let tick: ReturnType<typeof setInterval> | undefined;

  onMount(async () => {
    try {
      info = await invoke<AppInfo>('app_info');
      const settings = await invoke<Settings>('get_settings');
      const saved = settings.values['ui_lang'];
      if (typeof saved === 'string' && (LANGUAGES as readonly string[]).includes(saved)) lang = saved as Lang;
      unlisten = await Promise.all([
        listen<ScanEvent>('scan://progress', (ev) => onProgress(ev.payload)),
        listen<Finished>('scan://finished', (ev) => onFinished(ev.payload)),
        listen('ui://close-blocked', () => (closeBlocked = true)),
        listen<string>('ui://lang', (ev) => {
          if ((LANGUAGES as readonly string[]).includes(ev.payload)) lang = ev.payload as Lang;
        }),
        listen<CmdError>('ui://error', (ev) => (message = errorText(ev.payload.code))),
        listen<string>('ui://menu-action', (ev) => {
          if (ev.payload === 'refresh') void loadResults();
        }),
      ]);
    } catch {
      return; // no Tauri backend (tests)
    }
    await Promise.all([loadResults(), pollState()]);
    poll = setInterval(pollState, 3000);
    tick = setInterval(() => (nowMs = Date.now()), 1000);
  });

  onDestroy(() => {
    unlisten.forEach((u) => u());
    if (poll) clearInterval(poll);
    if (tick) clearInterval(tick);
  });
</script>

<header>
  <div>
    <h1>JobFinder</h1>
    <p class="muted">
      {tr('app.subtitle')}{#if info}&nbsp;· v{info.version}{/if}
    </p>
  </div>
  <label class="lang">
    {tr('app.language')}
    <select bind:value={lang} onchange={() => invoke('set_ui_lang', { lang }).catch(() => {})}>
      {#each LANGUAGES as l (l)}
        <option value={l}>{l.toUpperCase()}</option>
      {/each}
    </select>
  </label>
</header>

<main>
  <section class="scan">
    <button class="primary" onclick={startScan} disabled={scanning || otherProcess}>
      {scanning ? tr('scan.running') : tr('scan.start')}
    </button>
    {#if (scanning || otherProcess) && phase}
      <span>{tr(`scan.phase.${phase}`)}</span>
    {/if}
    {#if (scanning || otherProcess) && startedAt}
      <span class="muted">{tr('scan.elapsed', minSec(elapsedSecs(startedAt, nowMs)))}</span>
    {/if}
    {#if otherProcess && !scanning}
      <span class="muted">{tr('scan.other_process')}</span>
    {/if}
  </section>

  {#if closeBlocked}
    <p class="notice" role="alert">{tr('scan.close_blocked')}</p>
  {/if}
  {#if message}
    <p class="message" role="status">{message}</p>
  {/if}
  {#if (scanning || otherProcess) && log.length > 0}
    <pre class="log">{log.join('\n')}</pre>
  {/if}

  <h2>{tr('results.title')}</h2>
  {#if results === null || results.run_id === null}
    <p class="muted">{tr('results.none_yet')}</p>
  {:else if results.items.length === 0}
    <p class="muted">{tr('results.empty')}</p>
  {:else}
    <ul class="results">
      {#each results.items as item (item.job_id)}
        <li>
          <div class="row">
            <span class="title">{item.title}</span>
            {#if item.is_new}<span class="badge">{tr('results.new')}</span>{/if}
          </div>
          <div class="row muted">
            <span>{item.company}</span>
            <span>·</span>
            <span title={item.sal_net ? tr('results.approx') : undefined}
              >{salaryText(item) ?? tr('results.salary_unknown')}</span
            >
            <span>·</span>
            <span>{tr('results.score', { score: scoreText(item.score) })}</span>
            <span>·</span>
            <span>{item.site}</span>
            <button class="link" onclick={() => openJob(item.url)}>{tr('results.open')}</button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</main>

<style>
  header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 1rem 1.5rem;
    border-bottom: 1px solid color-mix(in srgb, var(--jf-fg) 12%, transparent);
  }
  h1 {
    margin: 0;
    font-size: 1.4rem;
  }
  h2 {
    font-size: 1.1rem;
    margin: 1.5rem 0 0.5rem;
  }
  header p {
    margin: 0.2rem 0 0;
  }
  main {
    padding: 1rem 1.5rem 2rem;
  }
  .muted {
    color: var(--jf-muted);
  }
  .scan {
    display: flex;
    align-items: center;
    gap: 1rem;
  }
  button.primary {
    background: var(--jf-accent);
    color: #fff;
    border: none;
    border-radius: 6px;
    padding: 0.5rem 1.4rem;
    font-size: 1rem;
    cursor: pointer;
  }
  button.primary:disabled {
    opacity: 0.6;
    cursor: default;
  }
  button.link {
    background: none;
    border: none;
    color: var(--jf-accent);
    cursor: pointer;
    padding: 0;
    font: inherit;
    margin-left: auto;
  }
  .notice {
    border-left: 3px solid var(--jf-accent);
    padding: 0.4rem 0.8rem;
  }
  .log {
    font-size: 0.8rem;
    color: var(--jf-muted);
    white-space: pre-wrap;
    margin: 0.5rem 0;
  }
  .results {
    list-style: none;
    padding: 0;
    margin: 0;
  }
  .results li {
    padding: 0.6rem 0;
    border-bottom: 1px solid color-mix(in srgb, var(--jf-fg) 8%, transparent);
  }
  .row {
    display: flex;
    gap: 0.5rem;
    align-items: baseline;
    flex-wrap: wrap;
  }
  .title {
    font-weight: 600;
  }
  .badge {
    font-size: 0.75rem;
    background: var(--jf-accent);
    color: #fff;
    border-radius: 4px;
    padding: 0 0.35rem;
  }
  .lang {
    display: flex;
    gap: 0.5rem;
    align-items: center;
  }
</style>
