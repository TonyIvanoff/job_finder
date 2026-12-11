// The Settings form (spec §8): read from `get_settings` values, check, and
// build the `save_settings` patch. Pure.

import { SITES, splitComma } from './jobs';

/** The editable form. */
export interface SettingsForm {
  regions: string[];
  keywords: string[];
  customSkills: string[];
  exclude: string;
  minScore: number;
  minFit: number;
  salaryMin: number;
  salaryTarget: number;
  salaryMax: number;
  includeUnknown: boolean;
  newWindowHours: number;
  maxAgeDays: number;
  strictEu: boolean;
  sites: string[];
}

/** A string list value, else `[]`. */
function strings(v: unknown): string[] {
  return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];
}

/** A number value, else `fallback`. */
function num(v: unknown, fallback: number): number {
  return typeof v === 'number' && Number.isFinite(v) ? v : fallback;
}

/** The form from the settings values (defaults as in spec §8 if missing). */
export function formOf(values: Record<string, unknown>): SettingsForm {
  return {
    regions: strings(values['regions'] ?? ['lt', 'eu']),
    keywords: strings(values['keywords']),
    customSkills: strings(values['profile.custom_skills']),
    exclude: strings(values['exclude']).join(', '),
    minScore: num(values['min_score'], 0.5),
    minFit: num(values['min_fit'], 0.4),
    salaryMin: num(values['salary.min'], 0),
    salaryTarget: num(values['salary.target'], 3000),
    salaryMax: num(values['salary.max'], 0),
    includeUnknown: values['salary.include_unknown'] !== false,
    newWindowHours: num(values['new_window_hours'], 24),
    maxAgeDays: num(values['max_age_days'], 30),
    strictEu: values['strict_eu_eligibility'] !== false,
    sites: values['sites'] === undefined ? SITES.map((s) => s.key) : strings(values['sites']),
  };
}

/** Problems as i18n keys under `settings.check.*`; empty = can save. */
export function checkForm(f: SettingsForm): string[] {
  const out: string[] = [];
  const unit = (x: number) => Number.isFinite(x) && x >= 0 && x <= 1;
  const money = (x: number) => Number.isFinite(x) && x >= 0;
  if (f.regions.length === 0) out.push('no_regions');
  if (!unit(f.minScore) || !unit(f.minFit)) out.push('threshold');
  if (![f.salaryMin, f.salaryTarget, f.salaryMax].every(money)) out.push('salary');
  else if (f.salaryMax > 0 && f.salaryMin > f.salaryMax) out.push('salary_max');
  if (!Number.isInteger(f.newWindowHours) || f.newWindowHours < 1) out.push('new_window');
  if (!Number.isInteger(f.maxAgeDays) || f.maxAgeDays < 0 || f.maxAgeDays > 365) out.push('max_age');
  return out;
}

/** The `save_settings` patch; the salary target is raised to the minimum (spec §8). */
export function patchOf(f: SettingsForm): Record<string, unknown> {
  return {
    regions: f.regions,
    keywords: f.keywords,
    profile: { custom_skills: f.customSkills },
    exclude: splitComma(f.exclude),
    min_score: f.minScore,
    min_fit: f.minFit,
    salary: {
      min: f.salaryMin,
      target: Math.max(f.salaryTarget, f.salaryMin),
      max: f.salaryMax,
      include_unknown: f.includeUnknown,
    },
    new_window_hours: f.newWindowHours,
    max_age_days: f.maxAgeDays,
    strict_eu_eligibility: f.strictEu,
    sites: f.sites,
  };
}

/** The reset button is enabled (same rule as Rust `confirm_ok`: trimmed, any case). */
export function resetEnabled(typed: string, word: string): boolean {
  return word.trim() !== '' && typed.trim().toUpperCase() === word.trim().toUpperCase();
}

/** A valid "HH:MM". */
export function validTime(s: string): boolean {
  const m = /^(\d{2}):(\d{2})$/.exec(s);
  return m !== null && Number(m[1]) < 24 && Number(m[2]) < 60;
}
