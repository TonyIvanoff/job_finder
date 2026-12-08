<script lang="ts">
  // Own portals (spec §3.2): list (toggle, delete), test, add after a
  // successful test of the same URL. Samples are site data: text only.
  import { api } from '../lib/api';
  import type { PortalTestView } from '../lib/bindings/PortalTestView';
  import { app } from '../lib/store.svelte';

  let name = $state('');
  let url = $state('');
  let pattern = $state('');
  let region = $state<'lt' | 'eu'>('lt');
  let test = $state<PortalTestView | null>(null);
  let testError = $state<string | null>(null);
  let busy = $state(false);
  let urlInput: HTMLInputElement | undefined = $state();

  const canAdd = $derived(test !== null && test.url === url.trim() && test.found > 0 && !busy);

  // Menu "Add job portal…" focuses the URL field.
  $effect(() => {
    if (app.focusPortal > 0) urlInput?.focus();
  });

  /** Test the URL (robots, fetch, link detection). */
  async function runTest(): Promise<void> {
    busy = true;
    test = null;
    testError = null;
    try {
      test = await api.portalTest(url.trim(), pattern.trim() || null);
      if (test.pattern && !pattern.trim()) pattern = test.pattern;
      if (test.found === 0) testError = app.err('NO_JOBS_FOUND');
    } catch (e) {
      testError = app.err((e as { code?: string })?.code ?? 'unknown');
    } finally {
      busy = false;
    }
  }

  /** Add the tested portal. */
  async function add(): Promise<void> {
    busy = true;
    try {
      app.portals = await api.portalAdd(name.trim(), url.trim(), pattern.trim() || null, region);
      name = url = pattern = '';
      test = null;
    } catch (e) {
      app.fail(e);
    } finally {
      busy = false;
    }
  }

  /** Switch a portal on or off. */
  async function toggle(id: string, enabled: boolean): Promise<void> {
    try {
      app.portals = await api.portalToggle(id, enabled);
    } catch (e) {
      app.fail(e);
    }
  }

  /** Delete a portal. */
  async function remove(id: string): Promise<void> {
    try {
      app.portals = await api.portalDelete(id);
    } catch (e) {
      app.fail(e);
    }
  }
</script>

<section aria-labelledby="portals-h">
  <h2 id="portals-h">★ {app.t('portals.title')}</h2>
  <p class="muted">{app.t('portals.hint')}</p>

  {#if app.portals.length > 0}
    <ul class="list">
      {#each app.portals as p (p.id)}
        <li>
          <label class="check">
            <input type="checkbox" checked={p.enabled} onchange={(e) => toggle(p.id, e.currentTarget.checked)} />
            <span><strong>★ {p.name}</strong> · {p.region === 'eu' ? '🌍 EU' : '🇱🇹 LT'}</span>
          </label>
          <span class="muted url">{p.url}</span>
          <button
            type="button"
            class="secondary"
            onclick={() => remove(p.id)}
            aria-label={app.t('portals.delete_named', { name: p.name })}>{app.t('portals.delete')}</button
          >
        </li>
      {/each}
    </ul>
  {/if}

  <div class="form">
    <label>
      {app.t('portals.url')}
      <input bind:this={urlInput} type="url" bind:value={url} placeholder="https://example.com/jobs?q=&#123;kw&#125;" />
    </label>
    <label>
      {app.t('portals.name')}
      <input type="text" bind:value={name} maxlength="40" />
    </label>
    <label>
      {app.t('portals.pattern')}
      <input type="text" bind:value={pattern} maxlength="80" placeholder="/job/" />
    </label>
    <label>
      {app.t('portals.region')}
      <select bind:value={region}>
        <option value="lt">🇱🇹 {app.t('card.region_lt')}</option>
        <option value="eu">🌍 {app.t('card.region_eu')}</option>
      </select>
    </label>
  </div>
  <div class="actions">
    <button type="button" class="secondary" onclick={runTest} disabled={busy || !url.trim() || app.scanning}
      >{busy ? app.t('portals.testing') : app.t('portals.test')}</button
    >
    <button type="button" class="primary" onclick={add} disabled={!canAdd}>{app.t('portals.add')}</button>
  </div>

  <div aria-live="polite">
    {#if testError}
      <p class="warn">⚠ {testError}</p>
    {/if}
    {#if test && test.found > 0}
      <p>
        ✅ {app.t('portals.found', { n: String(test.found), kind: test.kind.toUpperCase() })}
        {#if test.pattern}· {app.t('portals.detected', { pattern: test.pattern })}{/if}
      </p>
      <ul class="samples">
        {#each test.samples as [title, link] (link)}
          <li>
            <button type="button" class="link" onclick={() => api.open('url', link).catch(app.fail)}>{title}</button>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</section>

<style>
  h2 {
    font-size: 1.05rem;
  }
  .list {
    list-style: none;
    padding: 0;
    margin: 0 0 1rem;
  }
  .list li {
    display: flex;
    gap: 0.75rem;
    align-items: center;
    padding: 0.3rem 0;
    border-bottom: 1px solid var(--jf-border);
  }
  .url {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 0.85rem;
  }
  .check {
    display: flex;
    gap: 0.5rem;
    align-items: center;
  }
  .form {
    display: grid;
    grid-template-columns: 2fr 1fr 1fr 1fr;
    gap: 0.6rem;
  }
  .form label {
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
    font-size: 0.9rem;
  }
  .actions {
    display: flex;
    gap: 0.6rem;
    margin: 0.6rem 0;
  }
  .warn {
    background: var(--jf-warn-bg);
    border-radius: 4px;
    padding: 0.3rem 0.6rem;
  }
  .samples {
    margin: 0;
  }
  button.link {
    background: none;
    border: 0;
    padding: 0;
    color: var(--jf-accent);
    text-decoration: underline;
    text-align: left;
  }
  @media (max-width: 900px) {
    .form {
      grid-template-columns: 1fr;
    }
  }
</style>
