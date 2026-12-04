// Tax profile — the persisted shape of the simulator inputs.
//
// The API speaks snake_case (like the rest of the worker); the engine speaks
// camelCase. This module is the only place that knows both — one mapping, so
// the two cannot drift apart (the same discipline the rebalance page uses).

import type { AgeBand, TaxInputs } from './types.ts';

export interface TaxProfile {
  fy: string;
  age_band: AgeBand;
  gross_income: number;
  salaried: boolean;
  section_80c: number;
  section_80d_self: number;
  section_80d_parents: number;
  parents_senior_citizen: boolean;
  section_80ccd_1b: number;
  home_loan_interest: number;
  home_loan_full_cap: boolean;
}

export const AGE_BANDS: AgeBand[] = ['BELOW_60', '60_TO_79', '80_PLUS'];

/** No assumptions about the user's money — every field starts at zero. */
export const EMPTY_INPUTS: TaxInputs = {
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
};

export function inputsToProfile(inputs: TaxInputs, fy: string): TaxProfile {
  return {
    fy,
    age_band: inputs.ageBand,
    gross_income: inputs.grossIncome,
    salaried: inputs.salaried,
    section_80c: inputs.section80C,
    section_80d_self: inputs.section80DSelf,
    section_80d_parents: inputs.section80DParents,
    parents_senior_citizen: inputs.parentsSeniorCitizen,
    section_80ccd_1b: inputs.section80CCD1B,
    home_loan_interest: inputs.homeLoanInterest,
    home_loan_full_cap: inputs.homeLoanFullCap,
  };
}

const numberOr = (v: unknown, fallback: number): number => {
  const n = Number(v);
  return Number.isFinite(n) && n >= 0 ? n : fallback;
};

/**
 * Read a stored profile back into engine inputs. Returns null when the shape
 * is not recognisable — the stored value is user-writable, so it is data, not
 * a contract.
 */
export function profileToInputs(raw: unknown): TaxInputs | null {
  if (!raw || typeof raw !== 'object') return null;
  const p = raw as Record<string, unknown>;
  const ageBand = AGE_BANDS.includes(p.age_band as AgeBand) ? (p.age_band as AgeBand) : EMPTY_INPUTS.ageBand;
  return {
    ageBand,
    grossIncome: numberOr(p.gross_income, EMPTY_INPUTS.grossIncome),
    salaried: p.salaried === true,
    section80C: numberOr(p.section_80c, EMPTY_INPUTS.section80C),
    section80DSelf: numberOr(p.section_80d_self, EMPTY_INPUTS.section80DSelf),
    section80DParents: numberOr(p.section_80d_parents, EMPTY_INPUTS.section80DParents),
    parentsSeniorCitizen: p.parents_senior_citizen === true,
    section80CCD1B: numberOr(p.section_80ccd_1b, EMPTY_INPUTS.section80CCD1B),
    homeLoanInterest: numberOr(p.home_loan_interest, EMPTY_INPUTS.homeLoanInterest),
    homeLoanFullCap: p.home_loan_full_cap !== false,
  };
}
