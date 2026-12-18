// Debts router characterization tests — wave 7 of task 346.

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import router, { debtJson, type DebtRow } from './debts';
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
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, name TEXT NOT NULL, category TEXT,
  amount NUMERIC, interest_rate NUMERIC, emi_amount NUMERIC, due_date TEXT,
  status TEXT, paid_amount NUMERIC, started_at TEXT, notes TEXT,
  currency_code TEXT, created_at TEXT NOT NULL, updated_at TEXT
);
`;

const TOK1 = 'wave7-debts-tok-u1';
const TOK2 = 'wave7-debts-tok-u2';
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

  const add = db.prepare('INSERT INTO debts (id, user_id, name, category, amount, interest_rate, emi_amount, due_date, status, paid_amount, started_at, notes, currency_code, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)');
  add.bind('d1', 'u1', 'Home loan', 'Home', 1000, 10, 100, '2027-01-01', 'active', 200, '2025-01-01', 'notes', 'INR', '2026-01-02').run();
  add.bind('d2', 'u1', 'Old card', 'Card', 500, 0, 0, null, 'paid_off', 500, null, null, 'USD', '2026-01-01').run();
  add.bind('d3', 'u2', 'Foreign', null, 999, 5, 50, null, 'active', 0, null, null, 'USD', '2026-01-01').run();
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

describe('debtJson', () => {
  it('clamps remaining/progress and derives the payoff date from the EMI', async () => {
    const row = await db.prepare('SELECT * FROM debts WHERE id = ?').bind('d1').first<DebtRow>();
    expect(debtJson(row!)).toEqual({
      id: 'd1', name: 'Home loan', category: 'Home', amount: 1000,
      interest_rate: 10, emi_amount: 100, due_date: '2027-01-01', status: 'active',
      paid_amount: 200, remaining: 800, progress: 20,
      debt_free_date: '2027-02-15', months_remaining: 8,
      started_at: '2025-01-01', notes: 'notes', created_at: '2026-01-02',
      currency_code: 'INR', currency_symbol: '₹',
    });
  });

  it('floors remaining at zero on a fully paid debt and drops the date when there is no EMI', async () => {
    const row = await db.prepare('SELECT * FROM debts WHERE id = ?').bind('d2').first<DebtRow>();
    expect(debtJson(row!)).toMatchObject({
      remaining: 0, progress: 100, months_remaining: 0,
      debt_free_date: null, currency_symbol: '$',
    });
  });
});

describe('read routes', () => {
  it('indexes newest-first and filters by active', async () => {
    const all = await (await request('/')).json() as Array<{ id: string }>;
    expect(all.map((d) => d.id)).toEqual(['d1', 'd2']);
    const active = await (await request('/?active=true')).json() as Array<{ id: string }>;
    expect(active.map((d) => d.id)).toEqual(['d1']);
    expect((await (await request('/?active=1')).json() as Array<{ id: string }>).map((d) => d.id)).toEqual(['d1']);
  });

  it('scopes show to the session user', async () => {
    expect((await (await request('/d1')).json() as { id: string }).id).toBe('d1');
    expect((await request('/d3')).status).toBe(404);
    expect((await request('/', null)).status).toBe(401);
  });
});

describe('write routes', () => {
  it('validates the name and creates with numeric casts', async () => {
    const bad = await json('/', 'POST', { name: '  ' });
    expect(bad.status).toBe(422);
    expect(await bad.json()).toEqual({
      success: false, message: 'Validation failed', errors: ["Name can't be blank"],
    });
    const res = await json('/', 'POST', { name: 'Car', amount: '5000', paid_amount: '100', emi_amount: '200', interest_rate: '8' });
    expect(res.status).toBe(201);
    const b = await res.json() as Record<string, any>;
    expect(b).toMatchObject({ name: 'Car', amount: 5000, paid_amount: 100, remaining: 4900, months_remaining: 25 });
  });

  it('updates only supplied keys and returns the fresh projection', async () => {
    const res = await json('/d1', 'PUT', { paid_amount: 300 });
    expect(res.status).toBe(200);
    expect(await res.json()).toMatchObject({ paid_amount: 300, remaining: 700, name: 'Home loan' });
    expect((await json('/d3', 'PUT', { amount: 1 })).status).toBe(404);
  });

  it('deletes with the Rails message envelope', async () => {
    const res = await request('/d1', TOK1, { method: 'DELETE' });
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ message: 'Debt deleted' });
    expect((await request('/d3', TOK1, { method: 'DELETE' })).status).toBe(404);
  });

  it('simulates extra payments through the shared avalanche plan', async () => {
    const res = await json('/d1/simulate', 'POST', { extra_monthly_payment: 500, lump_sum_amount: 100 });
    expect(res.status).toBe(200);
    const b = await res.json() as Record<string, any>;
    expect(b.months).toBeGreaterThan(0);
    expect(b.total_interest).toBeGreaterThanOrEqual(0);
    expect(Array.isArray(b.schedule)).toBe(true);
    expect((await json('/d3/simulate', 'POST', {})).status).toBe(404);
  });
});
