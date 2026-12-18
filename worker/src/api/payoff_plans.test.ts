// Debt payoff plans router characterization tests — wave 7 of task 346.

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import router, { planJson, validatePlan, type DebtRow, type PlanRow } from './payoff_plans';
import { D1Database, openD1, seedSession } from './test-d1';

const SCHEMA = `
CREATE TABLE users (
  id TEXT PRIMARY KEY, email TEXT NOT NULL, first_name TEXT, last_name TEXT,
  avatar_url TEXT, onboarded INTEGER, theme TEXT, currency TEXT, timezone TEXT,
  created_at TEXT NOT NULL
);
CREATE TABLE sessions (
  token TEXT PRIMARY KEY, user_id TEXT NOT NULL, expires_at TEXT NOT NULL, revoked_at TEXT
);
CREATE TABLE debts (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, name TEXT NOT NULL, amount NUMERIC,
  interest_rate NUMERIC, emi_amount NUMERIC
);
CREATE TABLE debt_payoffs (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, name TEXT, strategy TEXT NOT NULL,
  extra_payment NUMERIC, months_saved INTEGER, debt_free_date TEXT,
  total_interest_paid NUMERIC, total_interest_saved NUMERIC, schedule TEXT,
  currency_code TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT
);
CREATE TABLE debt_payoff_debts (id TEXT PRIMARY KEY, debt_id TEXT NOT NULL, debt_payoff_id TEXT NOT NULL);
`;

const TOK1 = 'wave7-payoff-tok-u1';
const TOK2 = 'wave7-payoff-tok-u2';
let db: D1Database;

beforeEach(async () => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date('2026-06-15T12:00:00Z'));
  db = openD1(SCHEMA);
  const addUser = db.prepare('INSERT INTO users (id, email, first_name, last_name, avatar_url, onboarded, theme, currency, timezone, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)');
  addUser.bind('u1', 'a@b.c', 'A', 'B', null, 1, null, 'INR', 'IST', '2026-01-01').run();
  addUser.bind('u2', 'c@d.e', 'C', 'D', null, 1, null, 'USD', 'UTC', '2026-01-01').run();
  await seedSession(db, TOK1, 'u1');
  await seedSession(db, TOK2, 'u2');

  const addDebt = db.prepare('INSERT INTO debts (id, user_id, name, amount, interest_rate, emi_amount) VALUES (?, ?, ?, ?, ?, ?)');
  addDebt.bind('d1', 'u1', 'Big', 1200, 12, 100).run();
  addDebt.bind('d2', 'u1', 'Small', 500, 6, 50).run();
  addDebt.bind('d3', 'u2', 'Foreign', 900, 9, 90).run();

  const addPlan = db.prepare('INSERT INTO debt_payoffs (id, user_id, name, strategy, extra_payment, months_saved, debt_free_date, total_interest_paid, total_interest_saved, schedule, currency_code, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)');
  addPlan.bind('pl1', 'u1', 'Fast', 'avalanche', 100, 10, '2027-04-15', 120.5, 30.5, '[{"month":1}]', 'INR', '2026-01-02').run();
  addPlan.bind('pl2', 'u1', null, 'snowball', null, null, null, null, null, null, 'INR', '2026-01-01').run();
  addPlan.bind('pl3', 'u2', 'Foreign', 'avalanche', 0, null, null, null, null, null, 'USD', '2026-01-01').run();

  const addLink = db.prepare('INSERT INTO debt_payoff_debts (id, debt_id, debt_payoff_id) VALUES (?, ?, ?)');
  addLink.bind('j1', 'd1', 'pl1').run();
  addLink.bind('j2', 'd2', 'pl1').run();
});
afterEach(() => vi.useRealTimers());

function request(path: string, token: string | null = TOK1, init: RequestInit = {}) {
  const headers: Record<string, string> = { ...(init.headers as Record<string, string> | undefined) };
  if (token) headers.Cookie = `sampada_session=${token}`;
  return router.request(path, { ...init, headers }, {
    DB: db, ALLOWED_ORIGINS: 'http://localhost:5173',
  } as never);
}

function json(path: string, method: string, body: unknown, token: string | null = TOK1) {
  return request(path, token, {
    method, headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
  });
}

describe('pure helpers', () => {
  it('validatePlan emits both presence and inclusion errors for a blank strategy', () => {
    expect(validatePlan({})).toEqual(["Strategy can't be blank", 'Strategy is not included in the list']);
    expect(validatePlan({ strategy: 'snowball' })).toEqual([]);
    expect(validatePlan({ strategy: 'x' })).toEqual(['Strategy is not included in the list']);
  });

  it('planJson parses schedule and keeps full float precision', () => {
    const row = {
      id: 'pl1', name: 'Fast', strategy: 'avalanche', extra_payment: 100.123456,
      months_saved: 10, debt_free_date: '2027-04-15', total_interest_paid: 120.5,
      total_interest_saved: 30.5, schedule: '[{"month":1}]', currency_code: 'INR', created_at: '2026-01-02',
    } as PlanRow;
    const debts = [{ id: 'd1', name: 'Big', amount: 1200, interest_rate: 12, emi_amount: 100 }] as DebtRow[];
    expect(planJson(row, debts)).toMatchObject({
      extra_payment: 100.123456, schedule: [{ month: 1 }],
      debts: [{ id: 'd1', name: 'Big', amount: 1200, interest_rate: 12, emi_amount: 100 }],
    });
  });
});

describe('reads', () => {
  it('indexes newest-first with debts in join order and scopes to the user', async () => {
    const b = await (await request('/')).json() as Array<Record<string, any>>;
    expect(b.map((p) => p.id)).toEqual(['pl1', 'pl2']);
    expect(b[0].debts.map((d: { id: string }) => d.id)).toEqual(['d1', 'd2']);
    expect(b[0].schedule).toEqual([{ month: 1 }]);
    const foreign = await (await request('/', TOK2)).json() as Array<{ id: string }>;
    expect(foreign.map((p) => p.id)).toEqual(['pl3']);
  });

  it('shows one plan and 404s for another user', async () => {
    expect((await (await request('/pl1')).json() as { id: string }).id).toBe('pl1');
    expect((await request('/pl3')).status).toBe(404);
  });
});

describe('writes', () => {
  it('creates, links only owned debt ids, and saves the computed plan', async () => {
    const res = await json('/', 'POST', {
      debt_payoff: { name: 'New', strategy: 'snowball', extra_payment: '200', debt_ids: ['d2', 'd3', 'missing'] },
    });
    expect(res.status).toBe(201);
    const b = await (await res.json()) as Record<string, any>;
    expect(b).toMatchObject({ name: 'New', strategy: 'snowball', extra_payment: 200, currency_code: 'INR' });
    expect(b.debts.map((d: { id: string }) => d.id)).toEqual(['d2']);
    expect(b.months_saved).toBeGreaterThanOrEqual(0);
    expect(Array.isArray(b.schedule)).toBe(true);
    expect(b.debt_free_date).toMatch(/^\d{4}-\d{2}-\d{2}$/);
  });

  it('rejects a missing strategy', async () => {
    const res = await json('/', 'POST', { name: 'Bad' });
    expect(res.status).toBe(422);
    expect(await res.json()).toEqual({
      success: false, message: 'Validation failed',
      errors: ["Strategy can't be blank", 'Strategy is not included in the list'],
    });
  });

  it('rejects an explicit null strategy on update and recomputes a valid one', async () => {
    const bad = await json('/pl1', 'PUT', { strategy: null });
    expect(bad.status).toBe(422);
    expect((await bad.json() as { errors: string[] }).errors).toHaveLength(2);

    const ok = await json('/pl1', 'PUT', { strategy: 'snowball', debt_ids: [] });
    expect(ok.status).toBe(200);
    expect(await ok.json()).toMatchObject({ strategy: 'snowball', debts: [] });
  });

  it('deletes only the owner\'s plan with 204', async () => {
    expect((await request('/pl1', TOK1, { method: 'DELETE' })).status).toBe(204);
    expect(await db.prepare('SELECT id FROM debt_payoffs WHERE id = ?').bind('pl1').first()).toBeNull();
    expect((await request('/pl3', TOK1, { method: 'DELETE' })).status).toBe(404);
  });
});
