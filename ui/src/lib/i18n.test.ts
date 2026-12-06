import { afterEach, describe, expect, it } from 'vitest';
import { format, getLang, setLang, t } from './i18n';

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
