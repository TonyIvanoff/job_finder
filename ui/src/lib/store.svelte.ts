// The app state (plan 9.1): one rune store shared by all components. It
// loads data through `api`, follows scan events and polling (spec §11.3:
// every 1.5 s while scanning, 10 s otherwise) and holds the language.

import { api, errorCode, events, type JobStatus, type Unlisten } from './api';
import type { AppInfo } from './bindings/AppInfo';
import type { Finished } from './bindings/Finished';
import type { HistoryItem } from './bindings/HistoryItem';
import type { PortalView } from './bindings/PortalView';
import type { ResultItem } from './bindings/ResultItem';
import type { Results } from './bindings/Results';
import type { ScanEvent } from './bindings/ScanEvent';
import type { SummaryView } from './bindings/SummaryView';
import { errorMessage, isLang, setLang, translate, type Lang } from './i18n';
import { toast } from './toast-store.svelte';
import { scalePercent } from './scale';

/** Log lines kept in the progress panel. */
export const LOG_LINES = 60;
/** Poll interval while scanning, ms. */
export const POLL_SCANNING_MS = 1500;
/** Poll interval otherwise, ms. */
export const POLL_IDLE_MS = 10_000;

/** The tabs (spec §11.4). */
export const TABS = ['results', 'history', 'favourites', 'archive', 'scans', 'sources', 'profile', 'settings'] as const;
/** A tab id. */
export type Tab = (typeof TABS)[number];
/** The history-shaped lists (Full history, Favourites, Archive). */
export type ListKind = 'history' | 'favourites' | 'archive';

/** How each history-shaped list is loaded. */
const LOADERS: Record<ListKind, () => Promise<HistoryItem[]>> = {
  history: () => api.history(),
  favourites: () => api.favourites(),
  archive: () => api.archive(),
};

/** Everything the window shows. */
class AppStore {
  lang = $state<Lang>('en');
  info = $state<AppInfo | null>(null);
  summary = $state<SummaryView | null>(null);
  results = $state<Results | null>(null);
  history = $state<HistoryItem[] | null>(null);
  /** Favourite jobs (loaded on first visit). */
  favourites = $state<HistoryItem[] | null>(null);
  /** Archived jobs (loaded on first visit). */
  archive = $state<HistoryItem[] | null>(null);
  /** Editable settings (spec §8), as `get_settings` returns them. */
  settings = $state<Record<string, unknown> | null>(null);
  /** The stored CV's state: none, uploaded (not applied) or applied. */
  cvState = $state<'none' | 'uploaded' | 'applied'>('none');
  /** Own portals (spec §3.2). */
  portals = $state<PortalView[]>([]);
  tab = $state<Tab>('results');
  scanning = $state(false);
  otherProcess = $state(false);
  phase = $state<string | null>(null);
  lines = $state<string[]>([]);
  startedAt = $state<string | null>(null);
  closeBlocked = $state(false);
  /** Bumped when the window should focus a settings field (menu "Add job portal…"). */
  focusPortal = $state(0);
  /** Bumped on menu actions the Settings tab handles ("Daily scan…"). */
  focusSchedule = $state(0);

  /** Translate in the current language (reactive: reads `lang`). */
  t = (key: string, params: Record<string, string> = {}): string => translate(this.lang, key, params);

  /** The message for an error code. */
  err = (code: string): string => errorMessage(this.lang, code);

  /** Toast a failed call. */
  fail = (e: unknown): void => {
    toast(this.err(errorCode(e)), 'error');
  };

  /** Switch the language here (and in `t` for non-reactive callers). */
  setLangLocal(lang: Lang): void {
    this.lang = lang;
    setLang(lang);
    // Screen readers and hyphenation follow the page language.
    if (typeof document !== 'undefined') document.documentElement.lang = lang;
  }

  /** Switch the language and save it (menus follow). */
  async chooseLang(lang: Lang): Promise<void> {
    this.setLangLocal(lang);
    await api.setUiLang(lang).catch(this.fail);
  }

  /** Interface scale in percent (from the settings; 100 until they load). */
  get scale(): number {
    return scalePercent(this.settings?.['ui_scale']);
  }

  /** Save a new interface scale (percent); the window zooms. Kept on failure. */
  async chooseScale(percent: number): Promise<void> {
    const before = this.settings;
    this.settings = { ...(this.settings ?? {}), ui_scale: percent / 100 };
    try {
      await api.setUiScale(percent / 100);
    } catch (e) {
      this.settings = before;
      this.fail(e);
    }
  }

  /** Reload summary, results and the lists already loaded. */
  async refresh(): Promise<void> {
    try {
      const [summary, results] = await Promise.all([api.summary(), api.results()]);
      this.summary = summary;
      this.results = results;
      for (const kind of ['history', 'favourites', 'archive'] as const) {
        if (this[kind] !== null) this[kind] = await LOADERS[kind]();
      }
    } catch (e) {
      this.fail(e);
    }
  }

  /** Every loaded copy of a job (Results and the three lists). */
  private copies(jobId: string): ResultItem[] {
    const lists = [this.history, this.favourites, this.archive].flatMap((l) => (l ?? []).map((h) => h.item));
    return [...(this.results?.items ?? []), ...lists].filter((i) => i.job_id === jobId);
  }

  /** Mark or unmark a job as favourite; cards update in place. A favourite leaves the archive. */
  async toggleFavourite(item: ResultItem): Promise<void> {
    const on = !item.favourite;
    try {
      await api.setFavourite(item.job_id, on);
    } catch (e) {
      this.fail(e);
      return;
    }
    const wasArchived = item.archived_at !== '';
    for (const c of this.copies(item.job_id)) {
      c.favourite = on;
      if (on) c.archived_at = '';
    }
    await this.reloadAfterMark(['favourites', ...(on && wasArchived ? (['history', 'archive'] as const) : [])]);
  }

  /** Set a status, or clear it when it is already set; cards update in place. */
  async toggleStatus(item: ResultItem, status: JobStatus): Promise<void> {
    const next = item.status === status ? null : status;
    try {
      await api.setStatus(item.job_id, next);
    } catch (e) {
      this.fail(e);
      return;
    }
    for (const c of this.copies(item.job_id)) c.status = next ?? '';
    await this.reloadAfterMark([]);
  }

  /** After a mark: new counts, and the given lists again if they are loaded. */
  private async reloadAfterMark(kinds: ListKind[]): Promise<void> {
    try {
      this.summary = await api.summary();
      for (const kind of kinds) {
        if (this[kind] !== null) this[kind] = await LOADERS[kind]();
      }
    } catch (e) {
      this.fail(e);
    }
  }

  /** Delete the archived jobs for good; returns how many (null on failure). */
  async clearArchive(): Promise<number | null> {
    try {
      const n = await api.clearArchive();
      this.archive = [];
      await this.refresh();
      return n;
    } catch (e) {
      this.fail(e);
      return null;
    }
  }

  /** No search queries: the profile is empty (spec §7.4). */
  get profileEmpty(): boolean {
    const k = this.settings?.['keywords'];
    return this.settings !== null && (!Array.isArray(k) || k.length === 0);
  }

  /** Read whether a CV is stored and applied. */
  async loadCvState(): Promise<void> {
    try {
      const cv = await api.cvGet();
      this.cvState = cv === null ? 'none' : cv.applied ? 'applied' : 'uploaded';
    } catch {
      // Shown as "no CV"; the Profile tab reports errors itself.
    }
  }

  /** Portal id → name, for "★ name" labels. */
  get portalNames(): Record<string, string> {
    return Object.fromEntries(this.portals.map((p) => [p.id, p.name]));
  }

  /** Reload the own portals. */
  async loadPortals(): Promise<void> {
    try {
      this.portals = await api.portals();
    } catch (e) {
      this.fail(e);
    }
  }

  /** Reload the settings (after a CV apply/restore). */
  async loadSettings(): Promise<void> {
    try {
      this.settings = (await api.settings()).values;
    } catch (e) {
      this.fail(e);
    }
  }

  /** Load the full history (on first visit of the tab). */
  async loadHistory(): Promise<void> {
    await this.loadList('history');
  }

  /** Load one of the history-shaped lists (on first visit of its tab). */
  async loadList(kind: ListKind): Promise<void> {
    try {
      this[kind] = await LOADERS[kind]();
    } catch (e) {
      this.fail(e);
    }
  }

  /** Apply one progress event. */
  onProgress(e: ScanEvent): void {
    if (e.kind === 'started') {
      this.scanning = true;
    } else if (e.kind === 'phase') {
      this.phase = e.value;
    } else {
      this.lines = [...this.lines, e.value].slice(-LOG_LINES);
    }
  }

  /** A scan (or re-score) ended: reload, switch to Results, toast. */
  async onFinished(f: Finished): Promise<void> {
    this.scanning = false;
    this.phase = null;
    this.startedAt = null;
    this.closeBlocked = false;
    if (f.error) {
      toast(this.err(f.error.code), 'error');
    } else {
      toast(this.t('scan.done', { shown: String(f.shown), new: String(f.new) }));
    }
    this.tab = 'results';
    await this.refresh();
  }

  /** Start a scan. */
  async startScan(): Promise<void> {
    this.lines = [];
    this.phase = null;
    try {
      await api.scanStart();
      this.scanning = true;
      this.startedAt = new Date().toISOString();
    } catch (e) {
      this.fail(e);
      if (errorCode(e) === 'NO_KEYWORDS') this.tab = 'profile';
    }
  }

  /** Re-score the last scan with the current settings. */
  async startRescore(): Promise<void> {
    this.lines = [];
    try {
      await api.rescoreStart();
      this.scanning = true;
      this.startedAt = new Date().toISOString();
    } catch (e) {
      this.fail(e);
    }
  }

  /** Poll the scan state (another process's progress comes this way). */
  async poll(): Promise<void> {
    try {
      const s = await api.scanState();
      const wasOther = this.otherProcess;
      this.scanning = s.scanning;
      this.otherProcess = s.other_process;
      if (s.progress) {
        this.startedAt = s.progress.started_at;
        if (this.otherProcess) {
          this.phase = s.progress.phase;
          this.lines = s.progress.lines.slice(-LOG_LINES);
        }
      } else if (!this.scanning) {
        this.phase = null;
      }
      // Another process's scan just ended: its results are in the database.
      if (wasOther && !this.otherProcess) await this.refresh();
    } catch {
      // No backend (tests): nothing to poll.
    }
  }

  /** A menu item the window handles. */
  onMenu(id: string): void {
    const views: Record<string, Tab> = {
      view_results: 'results',
      view_history: 'history',
      view_favourites: 'favourites',
      view_archive: 'archive',
      view_scans: 'scans',
      view_sources: 'sources',
      view_settings: 'settings',
      view_profile: 'profile',
      settings: 'settings',
    };
    if (id in views) {
      this.tab = views[id];
    } else if (id === 'add_portal') {
      this.tab = 'settings';
      this.focusPortal++;
    } else if (id === 'daily_scan') {
      this.tab = 'settings';
      this.focusSchedule++;
    } else if (id === 'refresh') {
      void this.refresh();
    }
  }

  /** Load everything and subscribe; returns the cleanup. */
  async start(): Promise<() => void> {
    const subs: Unlisten[] = [];
    try {
      this.info = await api.appInfo();
      const settings = await api.settings();
      this.settings = settings.values;
      const saved = settings.values['ui_lang'];
      if (isLang(saved)) this.setLangLocal(saved);
      subs.push(
        await events.progress((e) => this.onProgress(e)),
        await events.finished((f) => void this.onFinished(f)),
        await events.closeBlocked(() => (this.closeBlocked = true)),
        await events.menuAction((id) => this.onMenu(id)),
        await events.lang((l) => isLang(l) && this.setLangLocal(l)),
        await events.error((e) => toast(this.err(e.code), 'error')),
      );
    } catch {
      return () => {};
    }
    await Promise.all([this.refresh(), this.poll(), this.loadPortals(), this.loadCvState()]);
    let timer: ReturnType<typeof setTimeout> | undefined;
    const loop = (): void => {
      timer = setTimeout(
        async () => {
          await this.poll();
          loop();
        },
        this.scanning || this.otherProcess ? POLL_SCANNING_MS : POLL_IDLE_MS,
      );
    };
    loop();
    return () => {
      subs.forEach((u) => u());
      if (timer) clearTimeout(timer);
    };
  }
}

/** The store. */
export const app = new AppStore();
