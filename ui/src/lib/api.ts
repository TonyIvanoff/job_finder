// Typed access to the Rust side (plan 9.1): one function per command and
// one subscriber per event. The backend is swappable so the UI runs in a
// plain browser with a mock (9.4) and in tests.

import type { AppInfo } from './bindings/AppInfo';
import type { CmdError } from './bindings/CmdError';
import type { CvView } from './bindings/CvView';
import type { Finished } from './bindings/Finished';
import type { HistoryItem } from './bindings/HistoryItem';
import type { PortalTestView } from './bindings/PortalTestView';
import type { PortalView } from './bindings/PortalView';
import type { QueryPreview } from './bindings/QueryPreview';
import type { ResetView } from './bindings/ResetView';
import type { Results } from './bindings/Results';
import type { ScanEvent } from './bindings/ScanEvent';
import type { ScanState } from './bindings/ScanState';
import type { ScheduleView } from './bindings/ScheduleView';
import type { Settings } from './bindings/Settings';
import type { SummaryView } from './bindings/SummaryView';

/** The user's status for a job ad (stored English key). */
export type JobStatus = 'applied' | 'rejected';

/** Stop listening. */
export type Unlisten = () => void;

/** What the UI needs from the host. */
export interface Backend {
  invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T>;
  listen<T>(event: string, cb: (payload: T) => void): Promise<Unlisten>;
  /** The native "Choose file…" dialog for a CV; `null` if cancelled. */
  pickCv(): Promise<string | null>;
  /** Files dropped on the window (paths); returns the unsubscribe. */
  onFileDrop(cb: (paths: string[]) => void): Promise<Unlisten>;
}

/** CV file types (spec §7.1; `.doc` is accepted so the app can explain why not). */
export const CV_EXTENSIONS = ['pdf', 'docx', 'doc', 'rtf', 'odt', 'txt', 'md'];

/** The Tauri host (loaded lazily so tests and the browser mock never touch it). */
const tauriBackend: Backend = {
  async invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
    const { invoke } = await import('@tauri-apps/api/core');
    return invoke<T>(cmd, args);
  },
  async listen<T>(event: string, cb: (payload: T) => void): Promise<Unlisten> {
    const { listen } = await import('@tauri-apps/api/event');
    return listen<T>(event, (e) => cb(e.payload));
  },
  async pickCv(): Promise<string | null> {
    const { open } = await import('@tauri-apps/plugin-dialog');
    const picked = await open({
      multiple: false,
      directory: false,
      filters: [{ name: 'CV', extensions: CV_EXTENSIONS }],
    });
    return typeof picked === 'string' ? picked : null;
  },
  async onFileDrop(cb: (paths: string[]) => void): Promise<Unlisten> {
    const { getCurrentWebview } = await import('@tauri-apps/api/webview');
    return getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type === 'drop') cb(e.payload.paths);
    });
  },
};

let backend: Backend = tauriBackend;

/** Use another backend (browser mock, tests). */
export function setBackend(b: Backend): void {
  backend = b;
}

export { errorCode } from './format';

/** The native file dialog (see [`Backend.pickCv`]). */
export function pickCv(): Promise<string | null> {
  return backend.pickCv();
}

/** Dropped files (see [`Backend.onFileDrop`]). */
export function onFileDrop(cb: (paths: string[]) => void): Promise<Unlisten> {
  return backend.onFileDrop(cb);
}

/** Call a command. */
function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return backend.invoke<T>(cmd, args);
}

export const api = {
  appInfo: () => call<AppInfo>('app_info'),
  summary: () => call<SummaryView>('get_summary'),
  scanState: () => call<ScanState>('get_scan_state'),
  results: (runId: number | null = null) => call<Results>('get_results', { runId }),
  history: () => call<HistoryItem[]>('get_history'),
  favourites: () => call<HistoryItem[]>('get_favourites'),
  archive: () => call<HistoryItem[]>('get_archive'),
  clearArchive: () => call<number>('clear_archive'),
  setFavourite: (jobId: string, on: boolean) => call<void>('set_favourite', { jobId, on }),
  setStatus: (jobId: string, status: JobStatus | null) => call<void>('set_status', { jobId, status }),
  settings: () => call<Settings>('get_settings'),
  saveSettings: (patch: Record<string, unknown>) => call<Settings>('save_settings', { patch }),
  parseQueries: (text: string, max: number) => call<QueryPreview>('parse_queries', { text, max }),
  setUiLang: (lang: string) => call<void>('set_ui_lang', { lang }),
  setUiScale: (scale: number) => call<void>('set_ui_scale', { scale }),
  cvGet: () => call<CvView | null>('cv_get'),
  cvUploadPath: (path: string) => call<CvView>('cv_upload_path', { path }),
  cvUploadBytes: (name: string, bytes: number[]) => call<CvView>('cv_upload_bytes', { name, bytes }),
  cvApply: (edits: { queries: string[]; groups: string[]; custom_skills: string[] } | null) =>
    call<CvView>('cv_apply', { edits }),
  cvRestore: () => call<CvView | null>('cv_restore'),
  scanStart: () => call<void>('scan_start'),
  rescoreStart: () => call<void>('rescore_start'),
  scheduleGet: () => call<ScheduleView>('schedule_get'),
  scheduleSet: (enabled: boolean, time: string | null) => call<ScheduleView>('schedule_set', { enabled, time }),
  portals: () => call<PortalView[]>('portals_list'),
  portalTest: (url: string, pattern: string | null) => call<PortalTestView>('portal_test', { url, pattern }),
  portalAdd: (name: string, url: string, pattern: string | null, region: string) =>
    call<PortalView[]>('portal_add', { name, url, pattern, region }),
  portalToggle: (id: string, enabled: boolean) => call<PortalView[]>('portal_toggle', { id, enabled }),
  portalDelete: (id: string) => call<PortalView[]>('portal_delete', { id }),
  open: (kind: 'url' | 'data_folder' | 'report' | 'config', url: string | null = null) =>
    call<void>('open_target', { kind, url }),
  exportView: (format: 'csv' | 'json', runId: number | null = null) => call<string>('export_view', { format, runId }),
  resetAll: (confirmWord: string) => call<ResetView>('reset_all', { confirmWord }),
};

/** Event subscriptions. */
export const events = {
  progress: (cb: (e: ScanEvent) => void) => backend.listen<ScanEvent>('scan://progress', cb),
  finished: (cb: (f: Finished) => void) => backend.listen<Finished>('scan://finished', cb),
  closeBlocked: (cb: () => void) => backend.listen<null>('ui://close-blocked', () => cb()),
  menuAction: (cb: (id: string) => void) => backend.listen<string>('ui://menu-action', cb),
  lang: (cb: (lang: string) => void) => backend.listen<string>('ui://lang', cb),
  error: (cb: (e: CmdError) => void) => backend.listen<CmdError>('ui://error', cb),
};
