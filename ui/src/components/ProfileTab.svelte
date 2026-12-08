<script lang="ts">
  // Profile / CV (spec §7): upload (drop zone, dialog, file input fallback),
  // parsed view (editable), apply / restore, re-score.
  import { onMount } from 'svelte';
  import { api, onFileDrop, pickCv } from '../lib/api';
  import type { CvView } from '../lib/bindings/CvView';
  import { app } from '../lib/store.svelte';
  import { dateTimeText } from '../lib/summary';
  import QueryField from './QueryField.svelte';
  import { toast } from '../lib/toast-store.svelte';

  /** Pre-filled "My skills" terms (spec §7.4). */
  const SKILLS_PREFILL = 30;

  let cv = $state<CvView | null>(null);
  let loaded = $state(false);
  let busy = $state(false);
  let applied = $state(false);
  /** Bumped to re-seed the editable fields from a new CV. */
  let seed = $state(0);
  let queries = $state<string[]>([]);
  let skills = $state<string[]>([]);
  let groups = $state<Record<string, boolean>>({});
  let fileInput: HTMLInputElement | undefined = $state();
  let dragOver = $state(false);

  const sortedGroups = $derived(cv ? [...cv.skills].sort((a, b) => b.terms.length - a.terms.length) : []);
  const userSkills = $derived(
    Array.isArray(app.settings?.['profile.custom_skills']) ? (app.settings['profile.custom_skills'] as string[]) : [],
  );
  const skillsInitial = $derived(
    userSkills.length > 0 || !cv
      ? userSkills
      : [...new Set(cv.skills.flatMap((g) => g.terms))].slice(0, SKILLS_PREFILL),
  );

  /** Show a CV (new upload or the stored one). */
  function show(v: CvView | null): void {
    cv = v;
    app.cvState = v === null ? 'none' : v.applied ? 'applied' : 'uploaded';
    groups = Object.fromEntries((v?.skills ?? []).map((g) => [g.group, true]));
    seed++;
  }

  onMount(() => {
    api
      .cvGet()
      .then((v) => show(v))
      .catch(app.fail)
      .finally(() => (loaded = true));
    let stop: (() => void) | undefined;
    void onFileDrop((paths) => {
      dragOver = false;
      if (paths[0]) void upload(() => api.cvUploadPath(paths[0]));
    })
      .then((u) => (stop = u))
      .catch(() => {});
    return () => stop?.();
  });

  /** Run an upload and show the result. */
  async function upload(call: () => Promise<CvView>): Promise<void> {
    busy = true;
    applied = false;
    try {
      const v = await call();
      show(v);
      toast(app.t('cv.uploaded', { n: String(v.queries.length) }));
    } catch (e) {
      app.fail(e);
    } finally {
      busy = false;
    }
  }

  /** "Choose file…": the native dialog, else the file input. */
  async function choose(): Promise<void> {
    let path: string | null;
    try {
      path = await pickCv();
    } catch {
      fileInput?.click();
      return;
    }
    if (path) await upload(() => api.cvUploadPath(path));
  }

  /** The file input fallback (and drops outside the native window). */
  async function fromFile(file: File | undefined): Promise<void> {
    if (!file) return;
    if (file.size > 10 * 1024 * 1024) {
      app.fail({ code: 'TOO_LARGE', detail: '' });
      return;
    }
    let buf: ArrayBuffer;
    try {
      buf = await readFile(file);
    } catch (e) {
      app.fail(e);
      return;
    }
    const bytes = Array.from(new Uint8Array(buf));
    await upload(() => api.cvUploadBytes(file.name, bytes));
  }

  /** A file's bytes (FileReader: works in every webview and in tests). */
  function readFile(file: File): Promise<ArrayBuffer> {
    return new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(reader.result as ArrayBuffer);
      reader.onerror = () => reject({ code: 'CV_UNREADABLE', detail: '' });
      reader.readAsArrayBuffer(file);
    });
  }

  /** Apply the edited profile. */
  async function apply(): Promise<void> {
    busy = true;
    try {
      const picked = Object.entries(groups)
        .filter(([, on]) => on)
        .map(([g]) => g);
      cv = await api.cvApply({ queries, groups: picked, custom_skills: skills });
      app.cvState = 'applied';
      applied = true;
      await app.loadSettings();
    } catch (e) {
      app.fail(e);
    } finally {
      busy = false;
    }
  }

  /** Put the previous settings back. */
  async function restore(): Promise<void> {
    busy = true;
    try {
      cv = await api.cvRestore();
      app.cvState = cv === null ? 'none' : cv.applied ? 'applied' : 'uploaded';
      applied = false;
      await app.loadSettings();
    } catch (e) {
      app.fail(e);
    } finally {
      busy = false;
    }
  }
</script>

<h2 class="visually-hidden">{app.t('tabs.profile')}</h2>
<p class="privacy">🔒 {app.t('cv.privacy')}</p>

<div
  class="drop"
  class:over={dragOver}
  role="group"
  aria-label={app.t('cv.drop')}
  ondragover={(e) => {
    e.preventDefault();
    dragOver = true;
  }}
  ondragleave={() => (dragOver = false)}
  ondrop={(e) => {
    e.preventDefault();
    dragOver = false;
    void fromFile(e.dataTransfer?.files[0]);
  }}
>
  <p>{app.t('cv.drop')}</p>
  <button type="button" class="secondary" onclick={choose} disabled={busy}>{app.t('cv.choose')}</button>
  <p class="muted small">{app.t('cv.formats')}</p>
  <input
    bind:this={fileInput}
    class="visually-hidden"
    type="file"
    tabindex="-1"
    aria-hidden="true"
    accept=".pdf,.docx,.doc,.rtf,.odt,.txt,.md"
    onchange={(e) => void fromFile((e.currentTarget as HTMLInputElement).files?.[0])}
  />
</div>

{#if !loaded}
  <p class="muted">{app.t('history.loading')}</p>
{:else if cv === null}
  <p class="muted">{app.t('cv.none')}</p>
{:else}
  {#if !cv.applied && !applied}
    <div class="todo" role="status">
      <p>{app.t('cv.todo')}</p>
      <button type="button" class="primary" onclick={apply} disabled={busy || queries.length === 0}
        >{app.t('cv.apply')}</button
      >
    </div>
  {/if}
  <section class="cv" aria-label={app.t('cv.parsed')}>
    <p>
      <strong>{cv.file_name}</strong> · {dateTimeText(cv.uploaded_at)} ·
      {cv.applied
        ? app.t('cv.applied', { date: cv.applied_at ? dateTimeText(cv.applied_at) : '' })
        : app.t('cv.not_applied')}
    </p>

    {#if cv.titles.length > 0}
      <h3>{app.t('cv.titles')}</h3>
      <ul class="chips">
        {#each cv.titles as title (title)}<li>{title}</li>{/each}
      </ul>
    {/if}

    {#key seed}
      <QueryField
        id="cv-queries"
        label={app.t('cv.queries')}
        max={25}
        kind="queries"
        initial={cv.queries}
        bind:items={queries}
      />
    {/key}

    {#if sortedGroups.length > 0}
      <fieldset>
        <legend>{app.t('cv.groups')}</legend>
        {#each sortedGroups as g (g.group)}
          <label class="check">
            <input type="checkbox" bind:checked={groups[g.group]} />
            <span><strong>{g.group}</strong> <span class="muted">{g.terms.join(', ')}</span></span>
          </label>
        {/each}
      </fieldset>
    {/if}

    {#key seed}
      <QueryField
        id="cv-skills"
        label={app.t('cv.skills')}
        max={60}
        kind="skills"
        initial={skillsInitial}
        bind:items={skills}
      />
    {/key}

    <dl>
      <dt>{app.t('cv.languages')}</dt>
      <dd>
        {cv.languages.map((l) => (cv?.basic_languages.includes(l) ? `${l} (${app.t('cv.basic')})` : l)).join(', ') ||
          '—'}
      </dd>
      <dt>{app.t('cv.years')}</dt>
      <dd>{cv.years ?? '—'}</dd>
      <dt>{app.t('cv.level')}</dt>
      <dd>{app.t(cv.senior ? 'cv.level_senior' : 'cv.level_mid')}</dd>
      <dt>{app.t('cv.city')}</dt>
      <dd>{cv.city ?? '—'}</dd>
    </dl>

    <div class="actions">
      <button type="button" class="primary" onclick={apply} disabled={busy || queries.length === 0}
        >{app.t('cv.apply')}</button
      >
      {#if cv.has_backup}
        <button type="button" class="secondary" onclick={restore} disabled={busy}>{app.t('cv.restore')}</button>
      {/if}
    </div>
    {#if applied}
      <div class="after" role="status">
        <p>✅ {app.t('cv.after_apply')}</p>
        <button
          type="button"
          class="secondary"
          disabled={app.scanning || app.otherProcess || !app.summary?.latest_run}
          onclick={() => app.startRescore()}>{app.t('settings.rescore')}</button
        >
        <button
          type="button"
          class="secondary"
          disabled={app.scanning || app.otherProcess}
          onclick={() => app.startScan()}>{app.t('scan.start')}</button
        >
      </div>
    {/if}
  </section>
{/if}

<style>
  .todo {
    background: var(--jf-warn-bg);
    border-radius: 6px;
    padding: 0.7rem 1rem;
    margin-bottom: 1rem;
    display: flex;
    gap: 1rem;
    align-items: center;
    justify-content: space-between;
    position: sticky;
    top: -1rem;
    z-index: 5;
  }
  .todo p {
    margin: 0;
  }
  .privacy {
    margin-top: 0;
  }
  .drop {
    border: 2px dashed var(--jf-border);
    border-radius: 8px;
    padding: 1.2rem;
    text-align: center;
    margin-bottom: 1rem;
  }
  .drop.over {
    border-color: var(--jf-accent);
    background: var(--jf-surface);
  }
  .drop p {
    margin: 0.3rem 0;
  }
  .small {
    font-size: 0.85rem;
  }
  h3 {
    font-size: 0.95rem;
    margin: 0.8rem 0 0.3rem;
  }
  .chips {
    list-style: none;
    padding: 0;
    margin: 0 0 0.8rem;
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
  fieldset {
    border: 1px solid var(--jf-border);
    border-radius: 6px;
    margin: 0 0 1rem;
  }
  .check {
    display: flex;
    gap: 0.5rem;
    align-items: baseline;
    padding: 0.15rem 0;
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 0.25rem 1rem;
  }
  dt {
    font-weight: 600;
  }
  dd {
    margin: 0;
  }
  .actions,
  .after {
    display: flex;
    gap: 0.6rem;
    align-items: center;
    flex-wrap: wrap;
    margin-top: 0.8rem;
  }
  .after p {
    margin: 0;
  }
</style>
