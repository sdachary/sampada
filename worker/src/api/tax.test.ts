import { describe, expect, it } from 'vitest';
import { validateProfile } from './tax';

const valid = {
  fy: '2026-27',
  age_band: 'BELOW_60',
  gross_income: 1500000,
  salaried: true,
  section_80c: 150000,
  section_80d_self: 25000,
  section_80d_parents: 0,
  parents_senior_citizen: false,
  section_80ccd_1b: 0,
  home_loan_interest: 200000,
  home_loan_full_cap: true,
};

describe('validateProfile', () => {
  it('accepts a well-formed profile', () => {
    const { profile, errors } = validateProfile(valid);
    expect(errors).toEqual([]);
    expect(profile).toEqual(valid);
  });

  it('rejects a non-object body', () => {
    expect(validateProfile(undefined).errors).toEqual(['Profile must be an object']);
    expect(validateProfile([]).errors).toEqual(['Profile must be an object']);
    expect(validateProfile('nope').errors).toEqual(['Profile must be an object']);
  });

  it('rejects a bad FY and an unknown age band', () => {
    const { errors } = validateProfile({ ...valid, fy: '26-27', age_band: 'TEENAGER' });
    expect(errors).toContain('fy must look like 2026-27');
    expect(errors).toContain('age_band is not included in the list');
  });

  it('rejects negative, non-numeric and absurd money values', () => {
    expect(validateProfile({ ...valid, gross_income: -1 }).errors)
      .toContain('gross_income must be a number between 0 and 1000000000000');
    expect(validateProfile({ ...valid, section_80c: '150000' }).errors)
      .toContain('section_80c must be a number between 0 and 1000000000000');
    expect(validateProfile({ ...valid, home_loan_interest: Infinity }).errors)
      .toContain('home_loan_interest must be a number between 0 and 1000000000000');
    expect(validateProfile({ ...valid, section_80d_self: Number.NaN }).errors)
      .toContain('section_80d_self must be a number between 0 and 1000000000000');
  });

  it('rejects flags that are not booleans', () => {
    const { errors } = validateProfile({ ...valid, salaried: 'yes', home_loan_full_cap: 1 });
    expect(errors).toContain('salaried must be true or false');
    expect(errors).toContain('home_loan_full_cap must be true or false');
  });
});
