// FY rule packs — one entry per financial year.
//
// Every number below was read off a primary source on 2026-12-04 (see
// `sources` on each pack). Nothing here may ship without a source URL and a
// `verifiedOn` date; a new budget means a new pack, never an edit in place —
// the saved profile pins the FY it was computed for.

import type { AgeBand, TaxPack } from './types.ts';

/** Income-tax Act, 2025 (in force 1 April 2026), as amended by Act No. 4 of 2026. */
const ACT_URL = 'https://www.incometaxindia.gov.in/income-tax-act-2025';
/**
 * The exact Act PDF the numbers below were read from. incometaxindia.gov.in
 * serves scripted requests with a 403, so the verified copy is the archived
 * one (the snapshot of the 25-08-2026 revision).
 */
const ACT_PDF_URL =
  'https://web.archive.org/web/20261114183116id_/https://www.incometaxindia.gov.in/documents/20117/43006/'
  + 'Income-tax-Act-2025_2026_2026-08-25_10-41-45_a1d3cd_en.pdf/'
  + 'b6240d88-c54c-d2b6-04ee-5703d0bcde4f?version=7.0&t=1790368852254';
/** Finance Bill 2026 — Memorandum explaining the provisions in the Finance Bill (Direct Taxes). */
const MEMO_URL = 'https://www.indiabudget.gov.in/doc/memo.pdf';
/** Finance Bill, 2026. */
const BILL_URL = 'https://www.indiabudget.gov.in/doc/Finance_Bill.pdf';

/** s.156(2) — new regime: no tax where total income is up to ₹12,00,000. */
const NEW_REGIME_REBATE_LIMIT = 12_00_000;
/** s.156(1) — old regime: rebate where total income is up to ₹5,00,000. */
const OLD_REGIME_REBATE_LIMIT = 5_00_000;

/**
 * FY 2026-27 (AY 2027-28).
 *
 * New regime — s.202(1) of the Income-tax Act, 2025: 4/8/12/16/20/24 slabs
 * at 0/5/10/15/20/25/30 %. The same table is in the Finance Bill 2026
 * Memorandum (rates for tax year 2026-27, s.202).
 *
 * Old regime — First Schedule, Part I-B, paragraph A (tax year 2026-27),
 * reproduced in the Finance Bill 2026 Memorandum: the basic exemption limit
 * moves with the age band.
 *
 * Rebate — s.156: ₹60,000 up to ₹12,00,000 in the new regime (with marginal
 * relief above it), ₹12,500 up to ₹5,00,000 in the old regime.
 *
 * Surcharge — s.202(3) for the new regime (10/15/25 %, the 37 % band does not
 * apply) and Paragraph F, Table 1 of the First Schedule, Part I-B for the old
 * regime (10/15/25/37 %). Marginal relief applies in both.
 *
 * Cess — 4 % on tax inclusive of surcharge, with no marginal relief.
 */
export const FY_2026_27: TaxPack = {
  fy: '2026-27',
  assessmentYear: '2027-28',
  act: 'Income-tax Act, 2025',
  newRegime: {
    slabs: [
      { upTo: 4_00_000, rate: 0 },
      { upTo: 8_00_000, rate: 0.05 },
      { upTo: 12_00_000, rate: 0.1 },
      { upTo: 16_00_000, rate: 0.15 },
      { upTo: 20_00_000, rate: 0.2 },
      { upTo: 24_00_000, rate: 0.25 },
      { upTo: null, rate: 0.3 },
    ],
    standardDeduction: 75_000,
    rebate: {
      maxRebate: 60_000,
      incomeLimit: NEW_REGIME_REBATE_LIMIT,
      marginalReliefAbove: NEW_REGIME_REBATE_LIMIT,
    },
    surcharge: [
      { from: 0, upTo: 50_00_000, rate: 0 },
      { from: 50_00_000, upTo: 1_00_00_000, rate: 0.1 },
      { from: 1_00_00_000, upTo: 2_00_00_000, rate: 0.15 },
      { from: 2_00_00_000, upTo: null, rate: 0.25 },
    ],
    maxSurchargeRate: 0.25,
  },
  oldRegime: {
    slabsByAge: {
      BELOW_60: [
        { upTo: 2_50_000, rate: 0 },
        { upTo: 5_00_000, rate: 0.05 },
        { upTo: 10_00_000, rate: 0.2 },
        { upTo: null, rate: 0.3 },
      ],
      '60_TO_79': [
        { upTo: 3_00_000, rate: 0 },
        { upTo: 5_00_000, rate: 0.05 },
        { upTo: 10_00_000, rate: 0.2 },
        { upTo: null, rate: 0.3 },
      ],
      '80_PLUS': [
        { upTo: 5_00_000, rate: 0 },
        { upTo: 10_00_000, rate: 0.2 },
        { upTo: null, rate: 0.3 },
      ],
    },
    standardDeduction: 50_000,
    rebate: {
      maxRebate: 12_500,
      incomeLimit: OLD_REGIME_REBATE_LIMIT,
      marginalReliefAbove: null,
    },
    surcharge: [
      { from: 0, upTo: 50_00_000, rate: 0 },
      { from: 50_00_000, upTo: 1_00_00_000, rate: 0.1 },
      { from: 1_00_00_000, upTo: 2_00_00_000, rate: 0.15 },
      { from: 2_00_00_000, upTo: 5_00_00_000, rate: 0.25 },
      { from: 5_00_00_000, upTo: null, rate: 0.37 },
    ],
    maxSurchargeRate: 0.37,
  },
  cessRate: 0.04,
  caps: {
    section80C: 1_50_000,
    section80CCD1B: 50_000,
    healthInsuranceSelf: { regular: 25_000, seniorCitizen: 50_000 },
    healthInsuranceParents: { regular: 25_000, seniorCitizen: 50_000 },
    homeLoanInterest: { selfOccupied: 2_00_000, fallback: 30_000 },
  },
  sources: [
    { label: 'Income-tax Act, 2025 — the PDF these numbers were read from (as amended by Act No. 4 of 2026, w.e.f. 1-4-2026)', url: ACT_PDF_URL },
    { label: 'Income-tax Act, 2025 — official page', url: ACT_URL },
    { label: 'Finance Bill 2026 — Memorandum (Direct Taxes)', url: MEMO_URL },
    { label: 'Finance Bill, 2026', url: BILL_URL },
  ],
  verifiedOn: '2026-12-04',
};

/** Every pack the app knows about, keyed by financial year. */
export const TAX_PACKS: Record<string, TaxPack> = {
  '2026-27': FY_2026_27,
};

export const CURRENT_FY = '2026-27';

export function packForFy(fy: string): TaxPack | null {
  return TAX_PACKS[fy] ?? null;
}

export const AGE_BAND_LABELS: Record<AgeBand, string> = {
  BELOW_60: 'Below 60',
  '60_TO_79': '60 to 79',
  '80_PLUS': '80 and above',
};
