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

/** Look `key` up in `tables[lang]`, then in English; `undefined` if neither has it. */
export function resolve(tables: Record<Lang, unknown>, lang: Lang, key: string): string | undefined {
  return lookup(tables[lang], key) ?? lookup(tables.en, key);
}

/** Translate `key` in `lang`: that language → English fallback → the key. */
export function translate(lang: Lang, key: string, params: Record<string, string> = {}): string {
  const value = resolve(TABLES, lang, key);
  if (value === undefined) {
    return key;
  }
  return Object.keys(params).length > 0 ? format(value, params) : value;
}

/** Translate `key` in the active language. */
export function t(key: string, params: Record<string, string> = {}): string {
  return translate(currentLang, key, params);
}

/** Whether `key` exists in English (the reference table). */
export function hasKey(key: string): boolean {
  return lookup(TABLES.en, key) !== undefined;
}

/** A user-facing message for an error code (`errors.<code>`, else the generic one). */
export function errorMessage(lang: Lang, code: string): string {
  return hasKey(`errors.${code}`) ? translate(lang, `errors.${code}`) : translate(lang, 'errors.unknown', { code });
}

/** Whether `s` is one of the interface languages. */
export function isLang(s: unknown): s is Lang {
  return typeof s === 'string' && (LANGUAGES as readonly string[]).includes(s);
}
