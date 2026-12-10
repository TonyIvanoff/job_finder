import { describe, expect, it } from 'vitest';
import { SCALE_MAX, SCALE_MIN, scalePercent } from './scale';

describe('scalePercent', () => {
  it('reads the stored factor as whole percent, clamped, 100 by default', () => {
    expect([scalePercent(1), scalePercent(0.85), scalePercent(1.25), scalePercent(1.1)]).toEqual([100, 85, 125, 110]);
    expect([scalePercent(0.5), scalePercent(3)]).toEqual([SCALE_MIN, SCALE_MAX]);
    expect([scalePercent(undefined), scalePercent('1.1'), scalePercent(Number.NaN)]).toEqual([100, 100, 100]);
  });
});
