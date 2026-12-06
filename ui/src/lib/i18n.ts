// UI-side loader for the shared i18n tables (same JSON files the Rust side
// compiles in with `include_str!` — see crates/jf-engine/src/i18n.rs).
//
// Rules (CLAUDE.md "i18n"):
// - every user-visible string exists in all three tables; English is default
//   and fallback;
// - the language switches reactively without a reload (Phase 9.1 wires this
//   to a store);
// - `{param}` placeholders are substituted by the caller.

import en from '../../../i18n/en.json';
import lt from '../../../i18n/lt.json';
import ru from '../../../i18n/ru.json';

export type Lang = 'en' | 'lt' | 'ru';

export const LANGUAGES: readonly Lang[] = ['en', 'lt', 'ru'] as const;

const TABLES: Record<Lang, unknown> = { en, lt, ru };

let currentLang: Lang = 'en';

/** Set the active language (persisted to settings by Phase 9). */
export function setLang(lang: Lang): void {
  currentLang = lang;
}

/** The active language. */
export function getLang(): Lang {
  return currentLang;
}

/** Follow a dotted key path (`"notifications.scan_done"`) through a table. */
function lookup(table: unknown, dotted: string): string | undefined {
  let current: unknown = table;
  for (const part of dotted.split('.')) {
    if (typeof current !== 'object' || current === null) {
      return undefined;
    }
    current = (current as Record<string, unknown>)[part];
  }
  return typeof current === 'string' ? current : undefined;
}

/** Replace `{name}` placeholders in `template` from `params`. */
export function format(template: string, params: Record<string, string>): string {
  return template.replace(/\{(\w+)\}/g, (match, name: string) => params[name] ?? match);
}

/** Translate `key`: active language → English fallback → the key itself. */
export function t(key: string, params: Record<string, string> = {}): string {
  const value = lookup(TABLES[currentLang], key) ?? lookup(TABLES.en, key);
  if (value === undefined) {
    return key;
  }
  return Object.keys(params).length > 0 ? format(value, params) : value;
}
