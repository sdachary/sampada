// Income-tax simulator — shared types.
//
// Section numbers refer to the Income-tax Act, 2025 (in force 1 April 2026).
// FY = financial year 2026-27, AY = assessment year 2027-28.

export type AgeBand = 'BELOW_60' | '60_TO_79' | '80_PLUS';
export type RegimeId = 'NEW' | 'OLD';

/** One income slab. `upTo` is the ceiling in rupees; null = open-ended. */
export interface Slab {
  upTo: number | null;
  /** Marginal rate as a fraction (0.05 = 5%). */
  rate: number;
}

/** One surcharge band. `from` is the income floor it applies from. */
export interface SurchargeBand {
  from: number;
  upTo: number | null;
  rate: number;
}

export interface RebateRule {
  /** Hard cap on the rebate (₹60,000 new regime, ₹12,500 old regime). */
  maxRebate: number;
  /** Total income at or below which the rebate applies. */
  incomeLimit: number;
  /** Above this income the rebate turns into marginal relief (new regime). */
  marginalReliefAbove: number | null;
}

export interface NewRegimeRules {
  slabs: Slab[];
  standardDeduction: number;
  rebate: RebateRule;
  surcharge: SurchargeBand[];
  /** No surcharge may exceed this rate under s.202 (the 37% band is out). */
  maxSurchargeRate: number;
}

export interface OldRegimeRules {
  slabsByAge: Record<AgeBand, Slab[]>;
  standardDeduction: number;
  rebate: RebateRule;
  surcharge: SurchargeBand[];
  maxSurchargeRate: number;
}

export interface TaxPack {
  fy: string;
  assessmentYear: string;
  act: string;
  newRegime: NewRegimeRules;
  oldRegime: OldRegimeRules;
  cessRate: number;
  caps: {
    section80C: number;
    section80CCD1B: number;
    /** s.126(2)(a) — self, spouse and dependent children. */
    healthInsuranceSelf: { regular: number; seniorCitizen: number };
    /** s.126(2)(b) — parents. */
    healthInsuranceParents: { regular: number; seniorCitizen: number };
    /** s.22(1)(b) + s.22(2) — interest on a residential house-property loan. */
    homeLoanInterest: { selfOccupied: number; fallback: number };
  };
  sources: { label: string; url: string }[];
  verifiedOn: string;
}

export interface TaxInputs {
  ageBand: AgeBand;
  /** Total income before any deduction, in rupees. */
  grossIncome: number;
  salaried: boolean;
  section80C: number;
  section80DSelf: number;
  section80DParents: number;
  /** Whether the parents covered by the 80D claim are senior citizens. */
  parentsSeniorCitizen: boolean;
  section80CCD1B: number;
  homeLoanInterest: number;
  /** Whether the self-occupied property was built with borrowed capital
   *  within five years — that is what lifts the s.22(2) cap to ₹2,00,000. */
  homeLoanFullCap: boolean;
}

export interface SlabRow {
  from: number;
  to: number | null;
  rate: number;
  taxable: number;
  tax: number;
}

export interface AllowedDeduction {
  label: string;
  section: string;
  claimed: number;
  cap: number;
  allowed: number;
  note?: string;
}

export interface RegimeResult {
  regime: RegimeId;
  grossIncome: number;
  taxableIncome: number;
  standardDeduction: number;
  deductions: AllowedDeduction[];
  slabs: SlabRow[];
  taxBeforeRebate: number;
  rebate: number;
  taxAfterRebate: number;
  surcharge: number;
  cess: number;
  totalTax: number;
  effectiveRate: number;
}

/** One band of gross incomes where the old regime comes out ahead. */
export interface CrossoverRange {
  /** First gross income on the scan grid where the old regime is cheaper. */
  from: number;
  /** Last gross income on the scan grid where the old regime is still cheaper. */
  to: number;
}

export interface Comparison {
  newRegime: RegimeResult;
  oldRegime: RegimeResult;
  winner: RegimeId;
  /** Absolute difference in total tax between the two regimes. */
  difference: number;
  /** Where the old regime wins (empty = it never does, up to the scan limit). */
  crossover: CrossoverRange[];
}
