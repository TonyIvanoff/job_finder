// WCAG AA contrast of the theme's text colours, light and dark (plan 9.1).
import { describe, expect, it } from 'vitest';
import css from '../app.css?raw';

/** The `--jf-*` variables of one block. */
function vars(block: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const m of block.matchAll(/--jf-([\w-]+):\s*(#[0-9a-fA-F]{6})/g)) out[m[1]] = m[2];
  return out;
}

const light = vars(css.slice(0, css.indexOf('@media')));
const dark = vars(css.slice(css.indexOf('@media'), css.indexOf('* {')));

/** Relative luminance of a #rrggbb colour. */
function lum(hex: string): number {
  const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  const [r, g, b] = c.map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** Contrast ratio. */
function contrast(a: string, b: string): number {
  const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
}

const PAIRS: [string, string][] = [
  ['fg', 'bg'],
  ['fg', 'surface'],
  ['muted', 'bg'],
  ['muted', 'surface'],
  ['accent', 'bg'],
  ['accent-fg', 'accent'],
  ['good', 'good-bg'],
  ['danger', 'danger-bg'],
  ['danger', 'bg'],
  ['fg', 'warn-bg'],
];

describe('theme contrast', () => {
  for (const [name, theme] of [
    ['light', light],
    ['dark', dark],
  ] as const) {
    for (const [fg, bg] of PAIRS) {
      it(`${name}: ${fg} on ${bg} ≥ 4.5`, () => {
        expect(theme[fg], fg).toBeDefined();
        expect(contrast(theme[fg], theme[bg])).toBeGreaterThanOrEqual(4.5);
      });
    }
  }
  for (const [name, theme] of [
    ['light', light],
    ['dark', dark],
  ] as const) {
    it(`${name}: focus ring and borders of controls ≥ 3 (non-text)`, () => {
      expect(contrast(theme['focus'], theme['bg'])).toBeGreaterThanOrEqual(3);
      expect(contrast(theme['focus'], theme['surface'])).toBeGreaterThanOrEqual(3);
      expect(contrast(theme['bar-strong'], theme['bg'])).toBeGreaterThanOrEqual(3);
    });
  }
  it('danger button: white on #b42318', () => {
    expect(contrast('#ffffff', '#b42318')).toBeGreaterThanOrEqual(4.5);
  });
});
