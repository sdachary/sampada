// Income-tax simulator — engine tests.
// Run: node --test test/tax.test.ts (or via npm test)
//
// The expected numbers are hand-computed from the Income-tax Act, 2025
// (s.202 slabs, s.19(1) standard deduction, s.156 rebate, s.123/124/126/22
// deduction caps) — not from the implementation, so a change in the engine
// that breaks the law fails here.

import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  FY_2026_27,
  computeRegime,
  compareRegimes,
  findCrossover,
  inputsToProfile,
  profileToInputs,
  rebateFor,
  taxOnSlabs,
} from '../src/lib/tax/index.ts';
import type { TaxInputs } from '../src/lib/tax/index.ts';

const PACK = FY_2026_27;

const inputs = (over: Partial<TaxInputs> = {}): TaxInputs => ({
  ageBand: 'BELOW_60',
  grossIncome: 0,
  salaried: false,
  section80C: 0,
  section80DSelf: 0,
  section80DParents: 0,
  parentsSeniorCitizen: false,
  section80CCD1B: 0,
  homeLoanInterest: 0,
  homeLoanFullCap: true,
  ...over,
});

test('slab tax: 11,25,000 under the new regime is 52,500', () => {
  const { tax, rows } = taxOnSlabs(11_25_000, PACK.newRegime.slabs);
  assert.equal(tax, 52_500);
  assert.equal(rows.length, 3);
  assert.deepEqual(rows.map((r) => r.rate), [0, 0.05, 0.1]);
});

test('new regime: ₹12,00,000 of salaried income pays nothing (rebate wipes the tax)', () => {
  const r = computeRegime(inputs({ grossIncome: 12_00_000, salaried: true }), 'NEW', PACK);
  assert.equal(r.taxableIncome, 11_25_000);
  assert.equal(r.taxBeforeRebate, 52_500);
  assert.equal(r.rebate, 52_500);
  assert.equal(r.totalTax, 0);
});

test('old regime at the same income: 1,63,800 with cess', () => {
  const r = computeRegime(inputs({ grossIncome: 12_00_000, salaried: true }), 'OLD', PACK);
  assert.equal(r.taxableIncome, 11_50_000);
  assert.equal(r.taxBeforeRebate, 1_57_500);
  assert.equal(r.rebate, 0);
  assert.equal(r.cess, 6_300);
  assert.equal(r.totalTax, 1_63_800);
});

test('old-regime rebate runs out above ₹5,00,000 of total income', () => {
  const below = computeRegime(inputs({ grossIncome: 5_50_000, salaried: true }), 'OLD', PACK);
  assert.equal(below.taxableIncome, 5_00_000);
  assert.equal(below.taxBeforeRebate, 12_500);
  assert.equal(below.rebate, 12_500);
  assert.equal(below.totalTax, 0);

  const above = computeRegime(inputs({ grossIncome: 5_50_001, salaried: true }), 'OLD', PACK);
  assert.equal(above.taxableIncome, 5_00_001);
  assert.equal(above.rebate, 0);
  assert.equal(above.taxBeforeRebate, 12_500.2);
  assert.equal(above.totalTax, 13_000.21);
});

test('new-regime marginal relief: the tax equals the income above ₹12,00,000', () => {
  const r = computeRegime(inputs({ grossIncome: 13_00_000, salaried: true }), 'NEW', PACK);
  assert.equal(r.taxableIncome, 12_25_000);
  assert.equal(r.taxBeforeRebate, 63_750);
  assert.equal(r.rebate, 38_750);
  assert.equal(r.taxAfterRebate, 25_000);
  assert.equal(r.cess, 1_000);
  assert.equal(r.totalTax, 26_000);
});

test('rebate helper: the new regime grants marginal relief above its income limit', () => {
  const rule = PACK.newRegime.rebate;
  assert.equal(rebateFor(rule, 12_00_000, 60_000), 60_000);
  // Above the limit the rebate is the tax in excess of the income above the
  // limit — so the tax left is exactly the excess (s.156(2)(b)).
  assert.equal(rebateFor(rule, 12_00_001, 50_000), 49_999);
  assert.equal(rebateFor(rule, 12_00_001, 10_000), 9_999);
});

test('surcharge and cess kick in above ₹50,00,000', () => {
  const r = computeRegime(inputs({ grossIncome: 60_00_000, salaried: true }), 'NEW', PACK);
  assert.equal(r.taxableIncome, 59_25_000);
  assert.equal(r.taxBeforeRebate, 13_57_500);
  assert.equal(r.rebate, 0);
  assert.equal(r.surcharge, 1_35_750);
  assert.equal(r.cess, 59_730);
  assert.equal(r.totalTax, 15_52_980);
});

test('the new regime allows only the standard deduction', () => {
  const r = computeRegime(inputs({
    grossIncome: 15_00_000,
    salaried: true,
    section80C: 1_50_000,
    section80DParents: 50_000,
    homeLoanInterest: 2_00_000,
  }), 'NEW', PACK);
  assert.equal(r.taxableIncome, 14_25_000);
  assert.ok(r.deductions.filter((d) => d.allowed > 0).every((d) => d.section === 's.19(1)'));
});

test('old-regime deduction caps: 80C ₹1.5L, 80CCD(1B) ₹50k, 80D by age, home loan by construction', () => {
  const r = computeRegime(inputs({
    grossIncome: 30_00_000,
    salaried: true,
    section80C: 2_00_000,
    section80CCD1B: 1_00_000,
    section80DSelf: 60_000,
    section80DParents: 60_000,
    parentsSeniorCitizen: false,
    homeLoanInterest: 3_00_000,
    homeLoanFullCap: true,
  }), 'OLD', PACK);
  const allowed = Object.fromEntries(r.deductions.map((d) => [d.section, d.allowed]));
  assert.equal(allowed['s.123'], 1_50_000);
  assert.equal(allowed['s.124(3)'], 50_000);
  assert.equal(allowed['s.126(2)(a)'], 25_000);
  assert.equal(allowed['s.126(2)(b)'], 25_000);
  assert.equal(allowed['s.22(1)(b)'], 2_00_000);

  const senior = computeRegime(inputs({
    grossIncome: 30_00_000,
    ageBand: '60_TO_79',
    section80DSelf: 60_000,
    section80DParents: 60_000,
    parentsSeniorCitizen: true,
    homeLoanInterest: 3_00_000,
    homeLoanFullCap: false,
  }), 'OLD', PACK);
  const seniorAllowed = Object.fromEntries(senior.deductions.map((d) => [d.section, d.allowed]));
  assert.equal(seniorAllowed['s.126(2)(a)'], 50_000);
  assert.equal(seniorAllowed['s.126(2)(b)'], 50_000);
  assert.equal(seniorAllowed['s.22(1)(b)'], 30_000);
});

test('comparison picks the cheaper regime and finds the bands where the old regime wins', () => {
  const profile = inputs({
    grossIncome: 15_00_000,
    salaried: true,
    section80C: 1_50_000,
    homeLoanInterest: 2_00_000,
  });
  const cmp = compareRegimes(profile, PACK);
  assert.equal(cmp.winner, 'NEW');
  assert.equal(cmp.newRegime.totalTax, 97_500);
  assert.equal(cmp.oldRegime.totalTax, 1_48_200);
  assert.equal(cmp.difference, 50_700);

  // The old regime does not win outright anywhere with these deductions — it
  // only comes out ahead in narrow windows around the surcharge band edges,
  // where its lower total income earns it a smaller surcharge.
  const bands = findCrossover(profile, PACK);
  assert.ok(bands.length > 0, 'expected at least one band where the old regime wins');
  for (const band of bands) {
    const old = computeRegime({ ...profile, grossIncome: band.from }, 'OLD', PACK);
    const neu = computeRegime({ ...profile, grossIncome: band.from }, 'NEW', PACK);
    assert.ok(old.totalTax < neu.totalTax, 'the old regime is cheaper at the start of a band');
    const oldEnd = computeRegime({ ...profile, grossIncome: band.to }, 'OLD', PACK);
    const neuEnd = computeRegime({ ...profile, grossIncome: band.to }, 'NEW', PACK);
    assert.ok(oldEnd.totalTax < neuEnd.totalTax, 'the old regime is cheaper at the end of a band');
  }
  // Outside the bands the new regime is at least as expensive.
  const between = 12_00_000;
  assert.ok(
    computeRegime({ ...profile, grossIncome: between }, 'NEW', PACK).totalTax
      <= computeRegime({ ...profile, grossIncome: between }, 'OLD', PACK).totalTax,
  );
});

test('the new regime rebate makes ₹10,00,000 of salary tax-free; the old regime charges ₹1,06,600', () => {
  const profile = inputs({ grossIncome: 10_00_000, salaried: true });
  const neu = computeRegime(profile, 'NEW', PACK);
  const old = computeRegime(profile, 'OLD', PACK);
  assert.equal(neu.taxBeforeRebate, 32_500);
  assert.equal(neu.rebate, 32_500);
  assert.equal(neu.totalTax, 0);
  assert.equal(old.taxBeforeRebate, 1_02_500);
  assert.equal(old.rebate, 0);
  assert.equal(old.totalTax, 1_06_600);
});

test('surcharge marginal relief: crossing ₹1 crore costs the old regime little', () => {
  // The old regime's total income is ₹3.5 lakh lower (the deductions), so it
  // crosses the ₹1 crore threshold later and its surcharge is smaller.
  const profile = inputs({
    grossIncome: 1_04_25_000,
    salaried: true,
    section80C: 1_50_000,
    homeLoanInterest: 2_00_000,
  });
  const old = computeRegime(profile, 'OLD', PACK);
  const neu = computeRegime(profile, 'NEW', PACK);
  assert.equal(old.taxableIncome, 1_00_25_000);
  assert.equal(old.taxBeforeRebate, 28_20_000);
  assert.equal(old.surcharge, 17_500); // marginal relief, not 15 % of the tax
  assert.equal(neu.taxableIncome, 1_03_50_000);
  assert.equal(neu.surcharge, 2_45_000);
  assert.ok(old.totalTax < neu.totalTax);
});

test('age band moves the old-regime basic exemption limit', () => {
  const young = computeRegime(inputs({ grossIncome: 12_00_000 }), 'OLD', PACK);
  const old = computeRegime(inputs({ grossIncome: 12_00_000, ageBand: '80_PLUS' }), 'OLD', PACK);
  assert.ok(old.taxBeforeRebate < young.taxBeforeRebate);
});

test('the saved-profile mapping round-trips without dropping a field', () => {
  // The worker speaks snake_case and the engine speaks camelCase; one mapping
  // owns both. A silent rename here is exactly how task 146 lost its knobs.
  const original = inputs({
    ageBand: '60_TO_79',
    grossIncome: 15_00_000,
    salaried: true,
    section80C: 1_50_000,
    section80DSelf: 25_000,
    section80DParents: 50_000,
    parentsSeniorCitizen: true,
    section80CCD1B: 50_000,
    homeLoanInterest: 2_00_000,
    homeLoanFullCap: false,
  });
  const profile = inputsToProfile(original, '2026-27');
  assert.equal(profile.section_80c, 1_50_000);
  assert.equal(profile.section_80ccd_1b, 50_000);
  assert.equal(profile.parents_senior_citizen, true);
  assert.equal(profile.home_loan_full_cap, false);
  assert.deepEqual(profileToInputs(profile), original);
});

test('a stored profile with junk falls back to zero, never to NaN', () => {
  const loaded = profileToInputs({
    fy: '2026-27',
    age_band: 'NOBODY',
    gross_income: 'abc',
    section_80c: -5,
    home_loan_interest: null,
  });
  assert.ok(loaded);
  assert.equal(loaded.grossIncome, 0);
  assert.equal(loaded.section80C, 0);
  assert.equal(loaded.homeLoanInterest, 0);
  assert.equal(loaded.ageBand, 'BELOW_60');
  assert.equal(profileToInputs('not a profile'), null);
});
