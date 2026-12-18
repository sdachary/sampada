// Budgets router characterization tests — wave 7 of task 346.

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import router, { budgetJson, periodLimit, periodStart } from './budgets';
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
CREATE TABLE budget_categories (id TEXT PRIMARY KEY, user_id TEXT NOT NULL, name TEXT NOT NULL);
CREATE TABLE budgets (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, budget_category_id TEXT NOT NULL,
  monthly_limit NUMERIC, currency_code TEXT, period TEXT, start_date TEXT,
  end_date TEXT, notes TEXT, household_id TEXT, created_at TEXT NOT NULL, updated_at TEXT
);
CREATE TABLE transactions (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, amount NUMERIC NOT NULL,
  transaction_type TEXT NOT NULL, transaction_date TEXT NOT NULL, budget_category_id TEXT
);
`;

const TOK1 = 'wave7-budget-tok-u1';
const TOK2 = 'wave7-budget-tok-u2';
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
  const addCat = db.prepare('INSERT INTO budget_categories (id, user_id, name) VALUES (?, ?, ?)');
  addCat.bind('c1', 'u1', 'Food').run();
  addCat.bind('c2', 'u1', 'Travel').run();

  const addBudget = db.prepare('INSERT INTO budgets (id, user_id, budget_category_id, monthly_limit, currency_code, period, start_date, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)');
  addBudget.bind('b1', 'u1', 'c1', 1000, 'INR', 'monthly', '2026-01-01', '2026-01-02').run();
  addBudget.bind('b2', 'u1', 'c2', 100, 'INR', 'weekly', null, '2026-01-01').run();
  addBudget.bind('b3', 'u2', 'c2', 500, 'USD', 'monthly', null, '2026-01-01').run();

  const addTxn = db.prepare('INSERT INTO transactions (id, user_id, amount, transaction_type, transaction_date, budget_category_id) VALUES (?, ?, ?, ?, ?, ?)');
  addTxn.bind('t1', 'u1', 300, 'expense', '2026-06-10', 'c1').run();
  addTxn.bind('t2', 'u1', 20, 'expense', '2026-06-15', 'c2').run();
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

describe('period helpers', () => {
  it('scales the limit by period', () => {
    expect(periodLimit('weekly', 100)).toBe(25);
    expect(periodLimit('monthly', 100)).toBe(100);
    expect(periodLimit('quarterly', 100)).toBe(300);
    expect(periodLimit('yearly', 100)).toBe(1200);
    expect(periodLimit(null, 100)).toBeNull();
  });

  it('uses Monday / month / quarter / year starts', () => {
    expect(periodStart('2026-06-15', 'weekly')).toBe('2026-06-15'); // Monday
    expect(periodStart('2026-06-15', 'monthly')).toBe('2026-06-01');
    expect(periodStart('2026-06-15', 'quarterly')).toBe('2026-04-01');
    expect(periodStart('2026-06-15', 'yearly')).toBe('2026-01-01');
    expect(periodStart('2026-06-15', null)).toBe('2026-06-15');
  });

  it('serializes category_name as the raw id (Rails quirk)', () => {
    expect(budgetJson({
      id: 'b1', budget_category_id: 'c1', monthly_limit: 1000, currency_code: null,
      period: 'monthly', start_date: null, end_date: null, notes: null,
      household_id: null, created_at: '2026-01-02', updated_at: '2026-01-02', user_id: 'u1',
    })).toEqual({
      id: 'b1', budget_category_id: 'c1', category_name: 'c1', monthly_limit: 1000,
      currency_code: 'INR', period: 'monthly', start_date: null, end_date: null,
      created_at: '2026-01-02',
    });
  });
});

describe('read routes', () => {
  it('indexes newest-first and scopes to the session user', async () => {
    const b = await (await request('/')).json() as Array<{ id: string }>;
    expect(b.map((x) => x.id)).toEqual(['b1', 'b2']);
    const foreign = await (await request('/', TOK2)).json() as Array<{ id: string }>;
    expect(foreign.map((x) => x.id)).toEqual(['b3']);
  });

  it('overview adds spent, remaining, usage and on_track', async () => {
    const b = await (await request('/overview')).json() as Array<Record<string, any>>;
    expect(b[0]).toMatchObject({ id: 'b1', spent: 300, remaining: 700, usage_pct: 30, on_track: true });
    expect(b[1]).toMatchObject({ id: 'b2', spent: 20, remaining: 5, usage_pct: 80, on_track: false });
  });

  it('shows one budget and 404s for another user', async () => {
    expect((await (await request('/b1')).json() as { id: string }).id).toBe('b1');
    expect((await request('/b3')).status).toBe(404);
  });
});

describe('write routes', () => {
  it('validates limit and period, then creates', async () => {
    const bad1 = await json('/', 'POST', { monthly_limit: 0, period: 'monthly' });
    expect((await bad1.json() as { errors: string[] }).errors).toEqual(['Monthly limit must be greater than 0']);
    const bad2 = await json('/', 'POST', { monthly_limit: 100, period: 'daily' });
    expect((await bad2.json() as { errors: string[] }).errors).toEqual(['Period is not included in the list']);

    const ok = await json('/', 'POST', { monthly_limit: '2500', period: 'monthly', budget_category_id: 'c1' });
    expect(ok.status).toBe(201);
    expect(await ok.json()).toMatchObject({ monthly_limit: 2500, period: 'monthly', budget_category_id: 'c1' });
  });

  it('updates only supplied keys and deletes with 204', async () => {
    const upd = await json('/b1', 'PUT', { monthly_limit: 1500 });
    expect(upd.status).toBe(200);
    expect(await upd.json()).toMatchObject({ monthly_limit: 1500, budget_category_id: 'c1' });
    expect((await json('/b3', 'PUT', { monthly_limit: 1 })).status).toBe(404);
    expect((await request('/b1', TOK1, { method: 'DELETE' })).status).toBe(204);
    expect((await request('/b3', TOK1, { method: 'DELETE' })).status).toBe(404);
  });
});
