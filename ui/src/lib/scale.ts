// Interface scale (spec §8 `ui_scale`): a slider in whole percent; the page's root font size follows it.

/** Smallest scale, percent. */
export const SCALE_MIN = 85;
/** Largest scale, percent. */
export const SCALE_MAX = 125;
/** Slider step, percent. */
export const SCALE_STEP = 5;

/** A stored `ui_scale` (1.0 = 100 %) as a whole percent in range; anything unreadable is 100. */
export function scalePercent(stored: unknown): number {
  const n = typeof stored === 'number' ? stored : Number.NaN;
  if (!Number.isFinite(n)) return 100;
  return Math.min(SCALE_MAX, Math.max(SCALE_MIN, Math.round(n * 100)));
}
