import { describe, expect, it } from 'vitest';
import { checkForm, formOf, patchOf, resetEnabled, validTime } from './settings-form';

describe('settings form', () => {
  it('defaults when values are missing', () => {
    const f = formOf({});
    expect(f.regions).toEqual(['lt', 'eu']);
    expect(f.sites.length).toBe(10);
    expect([f.minScore, f.minFit, f.salaryTarget, f.newWindowHours]).toEqual([0.5, 0.4, 3000, 24]);
    expect([f.includeUnknown, f.strictEu]).toEqual([true, true]);
    expect(checkForm(f)).toEqual([]);
  });

  it('reads values', () => {
    const f = formOf({
      regions: ['eu'],
      exclude: ['junior', 'intern'],
      'salary.include_unknown': false,
      'profile.custom_skills': ['sql'],
      sites: [],
    });
    expect([f.regions, f.exclude, f.includeUnknown, f.customSkills, f.sites]).toEqual([
      ['eu'],
      'junior, intern',
      false,
      ['sql'],
      [],
    ]);
  });

  it('checks', () => {
    const f = formOf({});
    expect(checkForm({ ...f, regions: [] })).toEqual(['no_regions']);
    expect(checkForm({ ...f, minScore: 1.2 })).toEqual(['threshold']);
    expect(checkForm({ ...f, salaryMin: -1 })).toEqual(['salary']);
    expect(checkForm({ ...f, salaryMin: 5000, salaryMax: 4000 })).toEqual(['salary_max']);
    expect(checkForm({ ...f, salaryMin: 5000, salaryMax: 0 })).toEqual([]);
    expect(checkForm({ ...f, newWindowHours: 0 })).toEqual(['new_window']);
    expect(checkForm({ ...f, maxAgeDays: 366 })).toEqual(['max_age']);
    expect(checkForm({ ...f, maxAgeDays: 0 })).toEqual([]);
    expect(f.maxAgeDays).toBe(30);
  });

  it('patch: nested keys, comma list, target forced ≥ min', () => {
    const p = patchOf({ ...formOf({}), exclude: 'junior, , intern', salaryMin: 4000, salaryTarget: 3000 });
    expect(p.exclude).toEqual(['junior', 'intern']);
    expect(p.salary).toEqual({ min: 4000, target: 4000, max: 0, include_unknown: true });
    expect(p.profile).toEqual({ custom_skills: [] });
    expect(Object.keys(p)).not.toContain('ui_lang');
  });

  it('reset gating and time', () => {
    expect(resetEnabled('', 'DELETE')).toBe(false);
    expect(resetEnabled('delet', 'DELETE')).toBe(false);
    expect(resetEnabled(' delete ', 'DELETE')).toBe(true);
    expect(resetEnabled('ištrinti', 'IŠTRINTI')).toBe(true);
    expect(resetEnabled('x', '')).toBe(false);
    expect([validTime('08:30'), validTime('24:00'), validTime('8:30'), validTime('07:60')]).toEqual([
      true,
      false,
      false,
      false,
    ]);
  });
});
