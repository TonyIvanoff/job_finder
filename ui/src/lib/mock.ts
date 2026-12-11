// A fake backend for `npm run dev` in a plain browser (plan 9.4) and for UI
// tests. In-memory, invented sample data, a simulated scan. Never part of
// the app build: main.ts imports it only in dev without a Tauri host.

import type { Backend, Unlisten } from './api';
import type { CvView } from './bindings/CvView';
import type { PortalView } from './bindings/PortalView';
import type { ResultItem } from './bindings/ResultItem';
import type { RunView } from './bindings/RunView';
import type { SummaryView } from './bindings/SummaryView';

/** Listeners by event name. */
type Listeners = Map<string, Set<(payload: unknown) => void>>;

/** A sample job. */
function job(n: number, over: Partial<ResultItem> = {}): ResultItem {
  return {
    job_id: `sample_${n}`,
    title: `Sample role ${n}`,
    company: `Company ${n}`,
    url: `https://example.com/jobs/${n}`,
    apply_url: n % 2 ? `https://example.com/apply/${n}` : `https://example.com/jobs/${n}`,
    favourite: false,
    status: '',
    archived_at: '',
    site: n % 2 ? 'cvbankas' : 'jobicy',
    details: '',
    score: Math.max(0, 0.9 - n * 0.07),
    fit: Math.max(0, 0.8 - n * 0.05),
    sal_lo: n % 3 ? 2500 + n * 100 : null,
    sal_hi: n % 3 ? 3500 + n * 100 : null,
    sal_net: n % 4 === 1,
    is_new: n < 3,
    region: n % 2 ? 'lt' : 'eu',
    geo: n % 2 ? 'Vilnius' : 'Remote (EU)',
    first_seen: '2026-12-01T08:00:00Z',
    last_seen: '2026-12-08T08:00:00Z',
    analysis: {
      matched: { management: ['project management', 'budget'] },
      missing: n % 2 ? ['analytics'] : [],
      flags: n === 4 ? ['language required: german'] : [],
      custom: n % 3 === 0 ? ['jira'] : [],
      role: 0.8,
      skills: 0.6,
      lang: 1,
      sen: n === 5 ? 0.3 : 1,
    },
    ...over,
  };
}

/** Delay for the simulated scan steps, ms (0 in tests). */
export interface MockOptions {
  stepMs?: number;
  /** Start with an empty profile and no scans. */
  empty?: boolean;
}

/** A fresh mock backend with its own state. */
export function mockBackend(opts: MockOptions = {}): Backend {
  const stepMs = opts.stepMs ?? 600;
  const listeners: Listeners = new Map();
  const emit = (event: string, payload: unknown): void => listeners.get(event)?.forEach((cb) => cb(payload));

  let settings: Record<string, unknown> = {
    ui_lang: 'en',
    ui_scale: 1,
    regions: ['lt', 'eu'],
    keywords: opts.empty ? [] : ['project manager', 'scrum'],
    'profile.custom_skills': ['jira'],
    exclude: [],
    min_score: 0.5,
    min_fit: 0.4,
    'salary.min': 0,
    'salary.target': 3000,
    'salary.max': 0,
    'salary.include_unknown': true,
    new_window_hours: 24,
    max_age_days: 30,
    strict_eu_eligibility: true,
    sites: [
      'linkedin',
      'cvbankas',
      'cvonline',
      'cvmarket',
      'cvlt',
      'linkedin_eu',
      'jobicy',
      'himalayas',
      'remoteok',
      'wwr',
    ],
    custom_sources: [],
  };
  let items: ResultItem[] = opts.empty ? [] : Array.from({ length: 6 }, (_, i) => job(i));
  /** Old job ads already in the archive. */
  let archived: ResultItem[] = opts.empty
    ? []
    : [6, 7].map((n) =>
        job(n, { is_new: false, first_seen: '2026-08-01T08:00:00Z', archived_at: '2026-11-01T08:00:00Z' }),
      );
  /** Every job, active and archived. */
  const allJobs = (): ResultItem[] => [...items, ...archived];
  /** Jobs as history rows. */
  const historyRows = (list: ResultItem[]) =>
    list.map((item, i) => ({
      item,
      times_matched: i + 1,
      in_latest: i !== 5 && item.archived_at === '',
      first_seen: item.first_seen,
      // New jobs were first shown by the latest scan; the rest by an earlier one (not in `runs`).
      first_run: item.is_new ? 1 : 0,
      first_run_started: item.is_new ? '2026-12-08T08:00:00Z' : '2026-12-01T08:00:00Z',
    }));
  /** Change one job wherever it is. */
  const patch = (jobId: unknown, change: Partial<ResultItem>): void => {
    const found = allJobs().some((j) => j.job_id === jobId);
    if (!found) fail('DB_NO_JOB');
    const upd = (j: ResultItem): ResultItem => (j.job_id === jobId ? { ...j, ...change } : j);
    items = items.map(upd);
    archived = archived.map(upd);
  };
  const runs: RunView[] = opts.empty
    ? []
    : [
        {
          id: 1,
          started: '2026-12-08T08:00:00Z',
          finished: '2026-12-08T08:14:00Z',
          regions: 'lt,eu',
          status: 'done',
          stats: { raw: 420, analyzed_full: 60, cut_salary: 12, cut_score: 300, shown: 6, new: 3 },
        },
      ];
  let portals: PortalView[] = [];
  let cv: CvView | null = null;
  let scanning = false;
  let schedule: { enabled: boolean; time: string | null } = { enabled: false, time: null };

  /** The summary as `get_summary` gives it. */
  const summary = (): SummaryView => {
    const done = runs.filter((r) => r.status === 'done');
    return {
      runs: [...runs].reverse(),
      latest_run: done.length ? done[done.length - 1].id : null,
      jobs_total: items.length * 40,
      matched_total: items.length + 4,
      runs_total: runs.length,
      favourites: allJobs().filter((j) => j.favourite).length,
      applied: allJobs().filter((j) => j.status === 'applied').length,
      rejected: allJobs().filter((j) => j.status === 'rejected').length,
      archived: archived.length,
      sources: done.length
        ? [
            { source: 'cvbankas', found: 120, requests: 6, state: { kind: 'ok' }, queued: 0, last_error: null },
            { source: 'jobicy', found: 40, requests: 2, state: { kind: 'ok' }, queued: 3, last_error: null },
            { source: 'wwr', found: 0, requests: 1, state: { kind: 'ok' }, queued: 0, last_error: null },
          ]
        : [],
      chart: done.map((r) => ({
        run_id: r.id,
        started: r.started,
        shown: r.stats?.shown ?? 0,
        new: r.stats?.new ?? 0,
      })),
      zero_sources: done.length >= 3 ? ['wwr'] : [],
    };
  };

  /** Run a fake scan: progress events, then a new run with the same jobs. */
  const fakeScan = (): void => {
    scanning = true;
    const id = runs.length + 1;
    const started = new Date().toISOString();
    runs.push({ id, started, finished: null, regions: 'lt,eu', status: 'running', stats: null });
    const steps: [string, unknown][] = [
      ['started', { run_id: id }],
      ['phase', 'collect'],
      ['log', 'CVbankas: 120'],
      ['log', 'Jobicy: 40'],
      ['phase', 'details'],
      ['log', 'details: 20 opened'],
      ['phase', 'analyse'],
      ['phase', 'save'],
    ];
    steps.forEach(([kind, value], i) => setTimeout(() => emit('scan://progress', { kind, value }), stepMs * (i + 1)));
    setTimeout(
      () => {
        if (items.length === 0) items = Array.from({ length: 6 }, (_, i) => job(i));
        items = items.map((it) => ({ ...it, is_new: false }));
        const run = runs[runs.length - 1];
        run.status = 'done';
        run.finished = new Date().toISOString();
        run.stats = { raw: 400, analyzed_full: 55, cut_salary: 10, cut_score: 290, shown: items.length, new: 0 };
        scanning = false;
        emit('scan://finished', { run_id: id, shown: items.length, new: 0, error: null });
      },
      stepMs * (steps.length + 1),
    );
  };

  /** A rejected call. */
  const fail = (code: string): never => {
    throw { code, detail: 'mock' };
  };

  /** One command. */
  const handle = (cmd: string, a: Record<string, unknown>): unknown => {
    switch (cmd) {
      case 'app_info':
        return {
          name: 'JobFinder',
          version: '0.0.0-mock',
          identifier: 'mock',
          os: 'browser',
          dataDirOverride: null,
          dataDir: '/mock/JobFinder',
        };
      case 'get_summary':
        return summary();
      case 'get_scan_state':
        return { scanning, other_process: false, progress: null };
      case 'get_results': {
        const done = runs.filter((r) => r.status === 'done');
        return { run_id: done.length ? done[done.length - 1].id : null, items };
      }
      case 'get_history':
        return historyRows(items);
      case 'get_favourites':
        return historyRows(allJobs().filter((j) => j.favourite));
      case 'get_archive':
        return historyRows(archived);
      case 'set_favourite': {
        const back = archived.find((j) => j.job_id === a.jobId && a.on);
        patch(a.jobId, { favourite: Boolean(a.on), ...(a.on ? { archived_at: '' } : {}) });
        if (back) {
          archived = archived.filter((j) => j.job_id !== a.jobId);
          items = [...items, { ...back, favourite: true, archived_at: '' }];
        }
        return null;
      }
      case 'set_status':
        if (a.status !== null && a.status !== 'applied' && a.status !== 'rejected') fail('BAD_STATUS');
        patch(a.jobId, { status: (a.status as string | null) ?? '' });
        return null;
      case 'clear_archive': {
        if (scanning) fail('SCAN_RUNNING');
        const n = archived.length;
        archived = [];
        return n;
      }
      case 'get_settings':
        return { values: settings };
      case 'save_settings': {
        const flat: Record<string, unknown> = {};
        const walk = (prefix: string, v: unknown): void => {
          if (v && typeof v === 'object' && !Array.isArray(v)) {
            for (const [k, x] of Object.entries(v)) walk(prefix ? `${prefix}.${k}` : k, x);
          } else flat[prefix] = v;
        };
        walk('', a.patch);
        if (Array.isArray(flat.regions) && flat.regions.length === 0) fail('NO_REGIONS');
        settings = { ...settings, ...flat };
        return { values: settings };
      }
      case 'parse_queries': {
        const text = String(a.text ?? '');
        const max = Number(a.max ?? 25);
        const found = [...text.matchAll(/"([^"]+)"|([^\s,;"]+)/g)].map((m) => (m[1] ?? m[2]).trim()).filter(Boolean);
        const unique = [...new Map(found.map((x) => [x.toLowerCase(), x.slice(0, 60)])).values()];
        const warnings = [
          ...((text.match(/"/g)?.length ?? 0) % 2 ? ['UNCLOSED_QUOTE'] : []),
          ...(unique.length > max ? ['OVER_MAX'] : []),
        ];
        return { items: unique.slice(0, max), total: unique.length, warnings };
      }
      case 'set_ui_scale':
        settings = { ...settings, ui_scale: a.scale };
        return null;
      case 'set_ui_lang':
        settings = { ...settings, ui_lang: a.lang };
        emit('ui://lang', a.lang);
        return null;
      case 'scan_start':
        if (scanning) fail('SCAN_RUNNING');
        if (!Array.isArray(settings.keywords) || settings.keywords.length === 0) fail('NO_KEYWORDS');
        fakeScan();
        return null;
      case 'rescore_start':
        if (!runs.some((r) => r.status === 'done')) fail('NO_SCAN_YET');
        setTimeout(
          () => emit('scan://finished', { run_id: runs.length, shown: items.length, new: 0, error: null }),
          stepMs,
        );
        return null;
      case 'cv_get':
        return cv;
      case 'cv_upload_path':
      case 'cv_upload_bytes': {
        const name =
          String(a.name ?? a.path ?? 'cv.pdf')
            .split(/[\\/]/)
            .pop() ?? 'cv.pdf';
        if (/\.doc$/i.test(name)) fail('DOC_UNSUPPORTED');
        cv = {
          file_name: name,
          uploaded_at: new Date().toISOString(),
          applied: false,
          applied_at: null,
          has_backup: cv?.has_backup ?? false,
          titles: ['Project Manager', 'Scrum Master'],
          skills: [
            { group: 'management', terms: ['project management', 'budget', 'stakeholders'] },
            { group: 'agile', terms: ['scrum', 'kanban'] },
          ],
          languages: ['english', 'lithuanian', 'german'],
          basic_languages: ['german'],
          years: 8,
          senior: true,
          city: 'Vilnius',
          queries: ['project manager', 'scrum master'],
          query_twins: [],
        };
        return cv;
      }
      case 'cv_apply': {
        if (!cv) return fail('NO_CV');
        const e = a.edits as { queries: string[]; custom_skills: string[] } | null;
        settings = { ...settings, keywords: e?.queries ?? cv.queries, 'profile.custom_skills': e?.custom_skills ?? [] };
        cv = { ...cv, applied: true, applied_at: new Date().toISOString(), has_backup: true };
        return cv;
      }
      case 'cv_restore':
        if (!cv?.has_backup) fail('NO_BACKUP');
        cv = cv ? { ...cv, applied: false, applied_at: null, has_backup: false } : null;
        return cv;
      case 'schedule_get':
        return schedule;
      case 'schedule_set':
        schedule = { enabled: Boolean(a.enabled), time: a.enabled ? String(a.time) : null };
        return schedule;
      case 'portals_list':
        return portals;
      case 'portal_test': {
        const url = String(a.url ?? '');
        if (!/^https?:\/\//.test(url) || /localhost|127\.0\.0\.1/.test(url)) fail('BAD_URL');
        return {
          url,
          found: 5,
          kind: 'html',
          pattern: '/job/',
          samples: [
            ['Sample posting A', 'https://example.com/job/a'],
            ['Sample posting B', 'https://example.com/job/b'],
          ],
        };
      }
      case 'portal_add': {
        const url = String(a.url);
        const id = new URL(url).hostname.replace(/[^a-z0-9]/g, '').slice(0, 12);
        portals = [
          ...portals,
          {
            id,
            name: String(a.name || new URL(url).hostname),
            url,
            pattern: (a.pattern as string) ?? null,
            region: String(a.region),
            enabled: true,
          },
        ];
        return portals;
      }
      case 'portal_toggle':
        portals = portals.map((p) => (p.id === a.id ? { ...p, enabled: Boolean(a.enabled) } : p));
        return portals;
      case 'portal_delete':
        portals = portals.filter((p) => p.id !== a.id);
        return portals;
      case 'open_target':
        if (a.kind === 'url') window.open(String(a.url), '_blank', 'noopener');
        return null;
      case 'export_view':
        return '/mock/JobFinder/reports/export.csv';
      case 'reset_all':
        if (
          String(a.confirmWord ?? '')
            .trim()
            .toUpperCase() !== 'DELETE'
        )
          fail('NOT_CONFIRMED');
        items = [];
        archived = [];
        runs.length = 0;
        portals = [];
        cv = null;
        settings = { ...settings, keywords: [], 'profile.custom_skills': [] };
        return { clean: true, remaining: [], schedule_left: false, errors: [] };
      default:
        return fail('NOT_MOCKED');
    }
  };

  return {
    async invoke<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
      return handle(cmd, args) as T;
    },
    async listen<T>(event: string, cb: (payload: T) => void): Promise<Unlisten> {
      const set = listeners.get(event) ?? new Set();
      listeners.set(event, set);
      const f = cb as (p: unknown) => void;
      set.add(f);
      return () => set.delete(f);
    },
    async pickCv(): Promise<string | null> {
      // No native dialog in a browser: the UI falls back to a file input.
      throw new Error('no dialog');
    },
    async onFileDrop(): Promise<Unlisten> {
      return () => {};
    },
  };
}
