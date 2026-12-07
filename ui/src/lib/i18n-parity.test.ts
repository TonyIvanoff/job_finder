// Every user-visible string exists in all three tables, with the same
// `{placeholders}` (CLAUDE.md "i18n").
import { describe, expect, it } from 'vitest';
import en from '../../../i18n/en.json';
import lt from '../../../i18n/lt.json';
import ru from '../../../i18n/ru.json';

/** All dotted leaf keys of a table, with their string values. */
function leaves(table: unknown, prefix = ''): Map<string, string> {
  const out = new Map<string, string>();
  for (const [k, v] of Object.entries(table as Record<string, unknown>)) {
    const key = prefix ? `${prefix}.${k}` : k;
    if (typeof v === 'string') {
      out.set(key, v);
    } else if (typeof v === 'object' && v !== null) {
      leaves(v, key).forEach((val, sub) => out.set(sub, val));
    }
  }
  return out;
}

/** The sorted `{name}` placeholders of a string. */
function placeholders(s: string): string[] {
  return [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();
}

describe('i18n parity', () => {
  const base = leaves(en);

  it('English has strings', () => {
    expect(base.size).toBeGreaterThan(0);
  });

  for (const [name, table] of [
    ['lt', lt],
    ['ru', ru],
  ] as const) {
    it(`${name} has exactly the English keys`, () => {
      expect([...leaves(table).keys()].sort()).toEqual([...base.keys()].sort());
    });

    it(`${name} keeps every placeholder and has no empty strings`, () => {
      for (const [key, value] of leaves(table)) {
        expect(value.trim(), key).not.toBe('');
        expect(placeholders(value), key).toEqual(placeholders(base.get(key) ?? ''));
      }
    });
  }
});
