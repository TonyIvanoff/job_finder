import { describe, expect, it } from 'vitest';
import { errorCode, salaryText, scoreText } from './format';

describe('salaryText', () => {
  it('formats ranges, single values and net conversions', () => {
    expect(salaryText({ sal_lo: 2500, sal_hi: 4000, sal_net: false })).toBe('2 500–4 000 €');
    expect(salaryText({ sal_lo: 3000, sal_hi: 3000, sal_net: null })).toBe('3 000 €');
    expect(salaryText({ sal_lo: null, sal_hi: 900, sal_net: true })).toBe('≈ 900 €');
    expect(salaryText({ sal_lo: null, sal_hi: null, sal_net: null })).toBeNull();
  });
});

describe('scoreText', () => {
  it('rounds and clamps to 0–100', () => {
    expect(scoreText(0.734)).toBe('73');
    expect(scoreText(1.2)).toBe('100');
    expect(scoreText(-1)).toBe('0');
  });
});

describe('errorCode', () => {
  it('reads CmdError codes and falls back to unknown', () => {
    expect(errorCode({ code: 'NO_KEYWORDS', detail: 'x' })).toBe('NO_KEYWORDS');
    expect(errorCode('boom')).toBe('unknown');
    expect(errorCode(null)).toBe('unknown');
  });
});
