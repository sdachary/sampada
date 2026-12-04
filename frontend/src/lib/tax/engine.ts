// Income-tax simulator — pure engine.
//
// Everything here is a function of (inputs, rule pack). No I/O, no dates, no
// randomness: the same numbers in, the same numbers out — which is what makes
// the FY rule pack testable.
//
// Section references are to the Income-tax Act, 2025.

import type {
  AgeBand,
  AllowedDeduction,
  Comparison,
  CrossoverRange,
  RebateRule,
  RegimeId,
  RegimeResult,
  Slab,
  SlabRow,
  SurchargeBand,
  TaxInputs,
  TaxPack,
} from './types.ts';

const round2 = (n: number): number => Math.round(n * 100) / 100;

const num = (v: unknown): number => {
  const n = Number(v);
  return Number.isFinite(n) ? n : 0;
};

/** Slab-wise tax on `income`. `slabs` are cumulative ceilings, lowest first. */
export function taxOnSlabs(income: number, slabs: Slab[]): { tax: number; rows: SlabRow[] } {
  const rows: SlabRow[] = [];
  let tax = 0;
  let from = 0;
  for (const slab of slabs) {
    const to = slab.upTo ?? Infinity;
    if (income <= from) break;
    const taxable = Math.min(income, to) - from;
    if (taxable <= 0) {
      from = to;
      continue;
    }
    const slabTax = round2(taxable * slab.rate);
    tax += slabTax;
    rows.push({ from, to: slab.upTo, rate: slab.rate, taxable: round2(taxable), tax: slabTax });
    from = to;
  }
  return { tax: round2(tax), rows };
}

/**
 * s.156 — rebate on income-tax.
 *
 * Up to the regime's income limit the rebate is the tax payable or the cap,
 * whichever is less. Above it, the new regime grants marginal relief: the
 * rebate equals the tax in excess of the income above the limit (s.156(2)(b)).
 */
export function rebateFor(rule: RebateRule, totalIncome: number, tax: number): number {
  if (totalIncome <= rule.incomeLimit) return round2(Math.min(tax, rule.maxRebate));
  if (rule.marginalReliefAbove !== null && totalIncome > rule.marginalReliefAbove) {
    const excess = totalIncome - rule.marginalReliefAbove;
    return round2(tax > excess ? tax - excess : 0);
  }
  return 0;
}

/**
 * Surcharge with marginal relief.
 *
 * The relief is the statutory one: the aggregate of tax and surcharge may not
 * exceed the tax payable on the income at the band's floor plus the income
 * above that floor.
 */
export function surchargeFor(
  totalIncome: number,
  tax: number,
  bands: SurchargeBand[],
  maxRate: number,
  taxAtIncome: (income: number) => number,
): number {
  const band = bands.find((b) => totalIncome <= (b.upTo ?? Infinity)) ?? bands[bands.length - 1];
  const rate = Math.min(band.rate, maxRate);
  if (rate <= 0 || tax <= 0) return 0;
  const surcharge = tax * rate;
  const cap = taxAtIncome(band.from) + (totalIncome - band.from);
  if (tax + surcharge > cap) return round2(Math.max(0, cap - tax));
  return round2(surcharge);
}

function deductionRows(inputs: TaxInputs, regime: RegimeId, pack: TaxPack) {
  const rows: AllowedDeduction[] = [];
  const senior = inputs.ageBand !== 'BELOW_60';
  const isNew = regime === 'NEW';
  const notAllowed = 'not allowed under the new regime (s.202(2))';

  const stdCap = isNew ? pack.newRegime.standardDeduction : pack.oldRegime.standardDeduction;
  const standardDeduction = inputs.salaried ? Math.min(stdCap, Math.max(0, num(inputs.grossIncome))) : 0;
  rows.push({
    label: 'Standard deduction',
    section: 's.19(1)',
    claimed: inputs.salaried ? stdCap : 0,
    cap: stdCap,
    allowed: standardDeduction,
    note: inputs.salaried ? 'limited to your salary' : 'salary income only',
  });

  rows.push({
    label: 'Section 80C — EPF, ELSS, PPF, life insurance, home-loan principal',
    section: 's.123',
    claimed: num(inputs.section80C),
    cap: pack.caps.section80C,
    allowed: isNew ? 0 : Math.min(num(inputs.section80C), pack.caps.section80C),
    note: isNew ? notAllowed : undefined,
  });

  rows.push({
    label: 'Section 80CCD(1B) — extra NPS contribution',
    section: 's.124(3)',
    claimed: num(inputs.section80CCD1B),
    cap: pack.caps.section80CCD1B,
    allowed: isNew ? 0 : Math.min(num(inputs.section80CCD1B), pack.caps.section80CCD1B),
    note: isNew ? notAllowed : 'the same money cannot also be claimed under s.123',
  });

  const selfCap = senior ? pack.caps.healthInsuranceSelf.seniorCitizen : pack.caps.healthInsuranceSelf.regular;
  rows.push({
    label: 'Section 80D — health insurance for you, spouse and children',
    section: 's.126(2)(a)',
    claimed: num(inputs.section80DSelf),
    cap: selfCap,
    allowed: isNew ? 0 : Math.min(num(inputs.section80DSelf), selfCap),
    note: isNew ? notAllowed : undefined,
  });

  const parentsCap = inputs.parentsSeniorCitizen
    ? pack.caps.healthInsuranceParents.seniorCitizen
    : pack.caps.healthInsuranceParents.regular;
  rows.push({
    label: 'Section 80D — health insurance for parents',
    section: 's.126(2)(b)',
    claimed: num(inputs.section80DParents),
    cap: parentsCap,
    allowed: isNew ? 0 : Math.min(num(inputs.section80DParents), parentsCap),
    note: isNew ? notAllowed : undefined,
  });

  const loanCap = inputs.homeLoanFullCap
    ? pack.caps.homeLoanInterest.selfOccupied
    : pack.caps.homeLoanInterest.fallback;
  rows.push({
    label: 'Home-loan interest — self-occupied property',
    section: 's.22(1)(b)',
    claimed: num(inputs.homeLoanInterest),
    cap: loanCap,
    allowed: isNew ? 0 : Math.min(num(inputs.homeLoanInterest), loanCap),
    note: isNew
      ? 'not allowed for a self-occupied property under the new regime (s.202(2)(a)(v))'
      : inputs.homeLoanFullCap
        ? undefined
        : '₹30,000 cap: the property was not built with borrowed capital within five years (s.22(2)(b))',
  });

  const total = round2(rows.reduce((sum, r) => sum + r.allowed, 0));
  return { rows, total, standardDeduction };
}

/** Tax under one regime. */
export function computeRegime(inputs: TaxInputs, regime: RegimeId, pack: TaxPack): RegimeResult {
  const gross = Math.max(0, num(inputs.grossIncome));
  const { rows, total: deductionTotal, standardDeduction } = deductionRows(inputs, regime, pack);
  const taxable = Math.max(0, round2(gross - deductionTotal));
  const slabs = regime === 'NEW' ? pack.newRegime.slabs : pack.oldRegime.slabsByAge[inputs.ageBand];
  const rebateRule = regime === 'NEW' ? pack.newRegime.rebate : pack.oldRegime.rebate;
  const bands = regime === 'NEW' ? pack.newRegime.surcharge : pack.oldRegime.surcharge;
  const maxRate = regime === 'NEW' ? pack.newRegime.maxSurchargeRate : pack.oldRegime.maxSurchargeRate;

  const { tax: taxBeforeRebate, rows: slabRows } = taxOnSlabs(taxable, slabs);
  const rebate = rebateFor(rebateRule, taxable, taxBeforeRebate);
  const taxAfterRebate = round2(taxBeforeRebate - rebate);

  // Surcharge marginal relief compares the tax+surcharge against the tax on
  // the income at the band's floor plus the income above that floor. The
  // floor is a *total income* (Chapter VI-A deductions are already netted
  // out of it), so it is taxed as-is.
  const taxAtIncome = (totalIncome: number): number => {
    const raw = taxOnSlabs(Math.max(0, totalIncome), slabs).tax;
    return round2(raw - rebateFor(rebateRule, totalIncome, raw));
  };
  const surcharge = surchargeFor(taxable, taxAfterRebate, bands, maxRate, taxAtIncome);
  const cess = round2((taxAfterRebate + surcharge) * pack.cessRate);
  const totalTax = round2(taxAfterRebate + surcharge + cess);

  return {
    regime,
    grossIncome: gross,
    taxableIncome: taxable,
    standardDeduction,
    deductions: rows,
    slabs: slabRows,
    taxBeforeRebate,
    rebate,
    taxAfterRebate,
    surcharge,
    cess,
    totalTax,
    effectiveRate: gross > 0 ? totalTax / gross : 0,
  };
}

const CROSSOVER_STEP = 25_000;
const CROSSOVER_MAX = 5_00_00_000;

/**
 * The bands of gross income where the old regime comes out ahead.
 *
 * Scanned rather than derived: the two regimes are piecewise linear but the
 * rebate, surcharge and marginal-relief cliffs make the crossing hard to
 * solve for, and a scan of a rupee-free range is cheap enough to run on
 * every keystroke.
 *
 * The answer is a set of bands, not one point. The old regime can win for a
 * few lakhs of income around a surcharge band edge — its total income is
 * lower because of the deductions, so it crosses the threshold later — and
 * lose again further up. Reporting only the first crossing would tell the
 * user something true but misleading, so every band comes back.
 */
export function findCrossover(inputs: TaxInputs, pack: TaxPack): CrossoverRange[] {
  const ranges: CrossoverRange[] = [];
  let open: CrossoverRange | null = null;
  for (let gross = 0; gross <= CROSSOVER_MAX; gross += CROSSOVER_STEP) {
    const n = computeRegime({ ...inputs, grossIncome: gross }, 'NEW', pack).totalTax;
    const o = computeRegime({ ...inputs, grossIncome: gross }, 'OLD', pack).totalTax;
    if (round2(o - n) < 0) {
      // negative ⇒ the old regime is cheaper
      if (open) open.to = gross;
      else open = { from: gross, to: gross };
    } else if (open) {
      ranges.push(open);
      open = null;
    }
  }
  if (open) ranges.push(open);
  return ranges;
}

/** Both regimes, the winner, the gap and the bands where the old regime wins. */
export function compareRegimes(inputs: TaxInputs, pack: TaxPack): Comparison {
  const newRegime = computeRegime(inputs, 'NEW', pack);
  const oldRegime = computeRegime(inputs, 'OLD', pack);
  return {
    newRegime,
    oldRegime,
    winner: newRegime.totalTax <= oldRegime.totalTax ? 'NEW' : 'OLD',
    difference: round2(Math.abs(newRegime.totalTax - oldRegime.totalTax)),
    crossover: findCrossover(inputs, pack),
  };
}

/** Slabs for a regime and age band — used by the breakdown table. */
export function slabsFor(regime: RegimeId, ageBand: AgeBand, pack: TaxPack): Slab[] {
  return regime === 'NEW' ? pack.newRegime.slabs : pack.oldRegime.slabsByAge[ageBand];
}
