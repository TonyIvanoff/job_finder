<script lang="ts">
  // Settings (spec §8): core settings, own portals, daily scan, files,
  // danger zone.
  import { onMount, untrack } from 'svelte';
  import { api } from '../lib/api';
  import { SITES } from '../lib/jobs';
  import { checkForm, formOf, patchOf, validTime, type SettingsForm } from '../lib/settings-form';
  import { app } from '../lib/store.svelte';
  import PortalsSection from './PortalsSection.svelte';
  import QueryField from './QueryField.svelte';
  import ResetDialog from './ResetDialog.svelte';

  let form = $state<SettingsForm>(formOf({}));
  /** Bumped to re-seed the query fields after a reload. */
  let seed = $state(0);
  let saved = $state(false);
  let saving = $state(false);
  let problems = $state<string[]>([]);
  let resetOpen = $state(false);
  let schedEnabled = $state(false);
  let schedTime = $state('08:00');
  let schedMsg = $state<string | null>(null);
  let schedSection: HTMLElement | undefined = $state();

  // Reload the form whenever the settings are replaced (save, CV apply, reset).
  $effect(() => {
    form = formOf(app.settings ?? {});
    untrack(() => seed++);
  });

  // Menu "Daily scan…" scrolls to the schedule.
  $effect(() => {
    if (app.focusSchedule > 0) schedSection?.scrollIntoView();
  });

  onMount(() => {
    api
      .scheduleGet()
      .then((s) => {
        schedEnabled = s.enabled;
        if (s.time) schedTime = s.time;
      })
      .catch(app.fail);
  });

  /** Check and save the form. */
  async function save(): Promise<void> {
    saved = false;
    problems = checkForm(form);
    if (problems.length > 0) return;
    saving = true;
    try {
      const s = await api.saveSettings(patchOf(form));
      app.settings = s.values;
      saved = true;
    } catch (e) {
      app.fail(e);
    } finally {
      saving = false;
    }
  }

  /** Install or remove the daily scan. */
  async function applySchedule(): Promise<void> {
    schedMsg = null;
    if (schedEnabled && !validTime(schedTime)) {
      schedMsg = app.err('BAD_TIME');
      return;
    }
    try {
      const s = await api.scheduleSet(schedEnabled, schedEnabled ? schedTime : null);
      schedEnabled = s.enabled;
      schedMsg = s.enabled ? app.t('schedule.on', { time: s.time ?? schedTime }) : app.t('schedule.off');
    } catch (e) {
      app.fail(e);
    }
  }

  /** Toggle a value in a list. */
  function toggle(list: string[], value: string, on: boolean): string[] {
    return on ? [...new Set([...list, value])] : list.filter((x) => x !== value);
  }
</script>

<form
  onsubmit={(e) => {
    e.preventDefault();
    void save();
  }}
>
  <fieldset>
    <legend>{app.t('settings.regions')}</legend>
    <label class="check"
      ><input
        type="checkbox"
        checked={form.regions.includes('lt')}
        onchange={(e) => (form.regions = toggle(form.regions, 'lt', e.currentTarget.checked))}
      />🇱🇹 {app.t('settings.region_lt')}</label
    >
    <label class="check"
      ><input
        type="checkbox"
        checked={form.regions.includes('eu')}
        onchange={(e) => (form.regions = toggle(form.regions, 'eu', e.currentTarget.checked))}
      />🌍 {app.t('settings.region_eu')}</label
    >
  </fieldset>

  {#key seed}
    <QueryField
      id="set-keywords"
      label={app.t('settings.keywords')}
      max={25}
      kind="queries"
      initial={form.keywords}
      bind:items={form.keywords}
    />
    <QueryField
      id="set-skills"
      label={app.t('settings.skills')}
      max={60}
      kind="skills"
      initial={form.customSkills}
      bind:items={form.customSkills}
    />
  {/key}

  <div class="grid">
    <label class="wide">
      {app.t('settings.exclude')}
      <input type="text" bind:value={form.exclude} />
    </label>
    <label>
      {app.t('settings.min_score')}
      <input type="number" min="0" max="1" step="0.05" bind:value={form.minScore} />
    </label>
    <label>
      {app.t('settings.min_fit')}
      <input type="number" min="0" max="1" step="0.05" bind:value={form.minFit} />
    </label>
    <label>
      {app.t('settings.salary_min')}
      <input type="number" min="0" step="100" bind:value={form.salaryMin} />
    </label>
    <label>
      {app.t('settings.salary_target')}
      <input type="number" min="0" step="100" bind:value={form.salaryTarget} />
    </label>
    <label>
      {app.t('settings.salary_max')}
      <input type="number" min="0" step="100" bind:value={form.salaryMax} />
    </label>
    <label>
      {app.t('settings.salary_unknown')}
      <select bind:value={form.includeUnknown}>
        <option value={true}>{app.t('settings.show')}</option>
        <option value={false}>{app.t('settings.hide')}</option>
      </select>
    </label>
    <label>
      {app.t('settings.new_window')}
      <input type="number" min="1" step="1" bind:value={form.newWindowHours} />
    </label>
    <label>
      {app.t('settings.max_age')}
      <input type="number" min="0" max="365" step="1" bind:value={form.maxAgeDays} />
    </label>
  </div>
  <p class="muted small">{app.t('settings.salary_hint')}</p>
  <label class="check"><input type="checkbox" bind:checked={form.strictEu} />{app.t('settings.strict_eu')}</label>

  <fieldset>
    <legend>{app.t('settings.sites')}</legend>
    <div class="sites">
      {#each SITES as s (s.key)}
        <label class="check"
          ><input
            type="checkbox"
            checked={form.sites.includes(s.key)}
            onchange={(e) => (form.sites = toggle(form.sites, s.key, e.currentTarget.checked))}
          />{s.label} <span class="tag">{s.region.toUpperCase()}</span></label
        >
      {/each}
    </div>
  </fieldset>

  {#if problems.length > 0}
    <ul class="warn" role="alert">
      {#each problems as p (p)}<li>{app.t(`settings.check.${p}`)}</li>{/each}
    </ul>
  {/if}
  <div class="actions">
    <button type="submit" class="primary" disabled={saving}>{app.t('settings.save')}</button>
    {#if saved}
      <span role="status">✅ {app.t('settings.saved')}</span>
      {#if app.summary?.latest_run}
        <button
          type="button"
          class="secondary"
          disabled={app.scanning || app.otherProcess}
          onclick={() => app.startRescore()}>{app.t('settings.rescore')}</button
        >
      {/if}
    {/if}
  </div>
</form>

<hr />
<PortalsSection />

<hr />
<section bind:this={schedSection} aria-labelledby="sched-h">
  <h2 id="sched-h">⏰ {app.t('schedule.title')}</h2>
  <p class="muted">{app.t('schedule.hint')}</p>
  <div class="actions">
    <label class="check"><input type="checkbox" bind:checked={schedEnabled} />{app.t('schedule.enable')}</label>
    <label class="check"
      >{app.t('schedule.time')} <input type="time" bind:value={schedTime} disabled={!schedEnabled} /></label
    >
    <button type="button" class="secondary" onclick={applySchedule}>{app.t('schedule.apply')}</button>
  </div>
  {#if schedMsg}<p role="status">{schedMsg}</p>{/if}
</section>

<hr />
<section aria-labelledby="files-h">
  <h2 id="files-h">📁 {app.t('files.title')}</h2>
  <div class="actions">
    <button type="button" class="secondary" onclick={() => api.open('data_folder').catch(app.fail)}
      >{app.t('menu.open_data_folder')}</button
    >
    <button type="button" class="secondary" onclick={() => api.open('report').catch(app.fail)}
      >{app.t('menu.open_report')}</button
    >
    <button type="button" class="secondary" onclick={() => api.open('config').catch(app.fail)}
      >{app.t('menu.open_config')}</button
    >
  </div>
  {#if app.info}
    <p class="muted small">{app.t('files.path', { path: app.info.dataDir })}</p>
  {/if}
</section>

<hr />
<section class="danger-zone" aria-labelledby="danger-h">
  <h2 id="danger-h">{app.t('reset.zone')}</h2>
  <p>{app.t('reset.zone_hint')}</p>
  <button type="button" class="danger" onclick={() => (resetOpen = true)}>🗑 {app.t('reset.title')}</button>
</section>

{#if resetOpen}
  <ResetDialog onclose={() => (resetOpen = false)} />
{/if}

<style>
  fieldset {
    border: 1px solid var(--jf-border);
    border-radius: 6px;
    margin: 0 0 1rem;
  }
  .check {
    display: inline-flex;
    gap: 0.4rem;
    align-items: center;
    margin-right: 1.2rem;
    padding: 0.15rem 0;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 0.7rem;
  }
  .grid label {
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
    font-size: 0.9rem;
  }
  .wide {
    grid-column: 1 / -1;
  }
  .sites {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(14rem, 1fr));
  }
  .tag {
    font-size: 0.75rem;
    border: 1px solid var(--jf-border);
    border-radius: 4px;
    padding: 0 0.3rem;
  }
  .small {
    font-size: 0.85rem;
  }
  .actions {
    display: flex;
    gap: 0.75rem;
    align-items: center;
    flex-wrap: wrap;
    margin: 0.6rem 0;
  }
  .warn {
    background: var(--jf-warn-bg);
    border-radius: 6px;
    padding: 0.5rem 0.5rem 0.5rem 1.6rem;
  }
  hr {
    border: 0;
    border-top: 1px solid var(--jf-border);
    margin: 1.5rem 0;
  }
  h2 {
    font-size: 1.05rem;
  }
  .danger-zone {
    border: 1px solid var(--jf-danger);
    border-radius: 6px;
    padding: 0.2rem 1rem 1rem;
  }
  .danger-zone h2 {
    color: var(--jf-danger);
  }
  @media (max-width: 900px) {
    .grid {
      grid-template-columns: 1fr 1fr;
    }
  }
</style>
