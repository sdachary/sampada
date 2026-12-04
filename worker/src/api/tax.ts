// Tax profile — the income-tax simulator's inputs.
//
// Stored as JSON in the existing `settings` table under the key
// `tax_profile` (settings(user_id, key, value) — no new table, no migration).
// The FY is pinned in the payload so a filed-year answer does not change when
// a new budget lands.

import { Hono } from 'hono';
import type { AppEnv } from '../index';
import { originGuard, requireAuth } from '../auth';
import { error, getSetting, jsonBody, setSetting, success } from './util';

const router = new Hono<AppEnv>();
router.use('*', originGuard, requireAuth);

const SETTING_KEY = 'tax_profile';
const AGE_BANDS = ['BELOW_60', '60_TO_79', '80_PLUS'];
/** ₹1 lakh crore — far beyond any real income, but finite. */
const MAX_MONEY = 1e12;

export type TaxProfile = {
  fy: string;
  age_band: string;
  gross_income: number;
  salaried: boolean;
  section_80c: number;
  section_80d_self: number;
  section_80d_parents: number;
  parents_senior_citizen: boolean;
  section_80ccd_1b: number;
  home_loan_interest: number;
  home_loan_full_cap: boolean;
};

const MONEY_FIELDS = [
  'gross_income',
  'section_80c',
  'section_80d_self',
  'section_80d_parents',
  'section_80ccd_1b',
  'home_loan_interest',
] as const;

const BOOL_FIELDS = ['salaried', 'parents_senior_citizen', 'home_loan_full_cap'] as const;

/** Trust boundary: the body comes from the browser, so nothing is assumed. */
export function validateProfile(body: unknown): { profile?: TaxProfile; errors: string[] } {
  const errors: string[] = [];
  if (!body || typeof body !== 'object' || Array.isArray(body)) {
    return { errors: ['Profile must be an object'] };
  }
  const raw = body as Record<string, unknown>;

  const fy = typeof raw.fy === 'string' ? raw.fy : '';
  if (!/^\d{4}-\d{2}$/.test(fy)) errors.push('fy must look like 2026-27');

  const ageBand = typeof raw.age_band === 'string' ? raw.age_band : '';
  if (!AGE_BANDS.includes(ageBand)) errors.push('age_band is not included in the list');

  for (const field of MONEY_FIELDS) {
    const v = raw[field];
    if (typeof v !== 'number' || !Number.isFinite(v) || v < 0 || v > MAX_MONEY) {
      errors.push(`${field} must be a number between 0 and ${MAX_MONEY}`);
    }
  }
  for (const field of BOOL_FIELDS) {
    if (typeof raw[field] !== 'boolean') errors.push(`${field} must be true or false`);
  }

  if (errors.length > 0) return { errors };

  const profile: TaxProfile = {
    fy,
    age_band: ageBand,
    gross_income: raw.gross_income as number,
    salaried: raw.salaried as boolean,
    section_80c: raw.section_80c as number,
    section_80d_self: raw.section_80d_self as number,
    section_80d_parents: raw.section_80d_parents as number,
    parents_senior_citizen: raw.parents_senior_citizen as boolean,
    section_80ccd_1b: raw.section_80ccd_1b as number,
    home_loan_interest: raw.home_loan_interest as number,
    home_loan_full_cap: raw.home_loan_full_cap as boolean,
  };
  return { profile, errors: [] };
}

router.get('/profile', async (c) => {
  const user = c.get('user');
  const raw = await getSetting(c, user.id, SETTING_KEY);
  if (!raw) return success(c, { profile: null });
  try {
    return success(c, { profile: JSON.parse(raw) });
  } catch {
    // A corrupt row is data, not a contract — treat it as "nothing saved".
    return success(c, { profile: null });
  }
});

router.put('/profile', async (c) => {
  const user = c.get('user');
  const body = await jsonBody<{ profile?: unknown }>(c);
  const { profile, errors } = validateProfile(body.profile);
  if (!profile) return error(c, 'Profile is invalid', 422, errors);
  await setSetting(c, user.id, SETTING_KEY, JSON.stringify(profile));
  return success(c, { profile });
});

export default router;
