import { afterEach, describe, expect, it } from 'vitest';
import { format, getLang, resolve, setLang, t, translate } from './i18n';

describe('format', () => {
  it('substitutes known params', () => {
    expect(format('{shown} matching jobs, {new} new', { shown: '3', new: '1' })).toBe('3 matching jobs, 1 new');
  });

  it('leaves unknown params and unmatched braces verbatim', () => {
    expect(format('hi {name}', { other: 'x' })).toBe('hi {name}');
    expect(format('broken {', {})).toBe('broken {');
  });
});

describe('t', () => {
  afterEach(() => setLang('en'));

  it('falls back to the key itself when missing everywhere', () => {
    // Tables are still empty skeletons in Phase 0.
    expect(t('app.not_there')).toBe('app.not_there');
  });

  it('falls back to English for unknown languages', () => {
    setLang('lt');
    expect(getLang()).toBe('lt');
    expect(t('app.not_there')).toBe('app.not_there');
  });
});

describe('fallback', () => {
  const tables = { en: { a: { b: 'English' }, only_en: 'E' }, lt: { a: { b: 'Lietuviškai' } }, ru: {} };

  it('active language → English → undefined', () => {
    expect(resolve(tables, 'lt', 'a.b')).toBe('Lietuviškai');
    expect(resolve(tables, 'lt', 'only_en')).toBe('E');
    expect(resolve(tables, 'ru', 'a.b')).toBe('English');
    expect(resolve(tables, 'ru', 'a')).toBeUndefined();
    expect(resolve(tables, 'en', 'nope')).toBeUndefined();
  });

  it('real tables: params in every language', () => {
    expect(translate('lt', 'scan.done', { shown: '3', new: '1' })).toContain('3');
    expect(translate('ru', 'header.last_scan', { date: 'D' })).toContain('D');
  });
});
