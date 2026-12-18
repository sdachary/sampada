// Onboarding router characterization tests — wave 7 of task 346.

import { beforeEach, describe, expect, it } from 'vitest';
import router from './onboarding';
import { D1Database, openD1, seedSession } from './test-d1';

const SCHEMA = `
CREATE TABLE users (
  id TEXT PRIMARY KEY, email TEXT NOT NULL, first_name TEXT, last_name TEXT,
  avatar_url TEXT, onboarded INTEGER, theme TEXT, currency TEXT, timezone TEXT,
  created_at TEXT NOT NULL, updated_at TEXT
);
CREATE TABLE sessions (
  token TEXT PRIMARY KEY, user_id TEXT NOT NULL, expires_at TEXT NOT NULL, revoked_at TEXT
);
CREATE TABLE transactions (id TEXT PRIMARY KEY, user_id TEXT NOT NULL, amount NUMERIC NOT NULL, transaction_type TEXT NOT NULL);
CREATE TABLE debts (id TEXT PRIMARY KEY, user_id TEXT NOT NULL, amount NUMERIC, paid_amount NUMERIC, status TEXT);
CREATE TABLE portfolios (id TEXT PRIMARY KEY, user_id TEXT NOT NULL);
CREATE TABLE insurance_policies (id TEXT PRIMARY KEY, user_id TEXT NOT NULL);
CREATE TABLE budgets (id TEXT PRIMARY KEY, user_id TEXT NOT NULL);
`;

const TOK = 'wave7-onboarding-tok';
let db: D1Database;

beforeEach(async () => {
  db = openD1(SCHEMA);
  const addUser = db.prepare('INSERT INTO users (id, email, first_name, last_name, avatar_url, onboarded, theme, currency, timezone, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)');
  addUser.bind('u1', 'a@b.c', 'A', 'B', null, 0, null, 'INR', 'IST', '2026-01-01').run();
  addUser.bind('u2', 'c@d.e', 'C', 'D', null, 0, null, 'USD', 'UTC', '2026-01-01').run();
  await seedSession(db, TOK, 'u1');

  const addTxn = db.prepare('INSERT INTO transactions (id, user_id, amount, transaction_type) VALUES (?, ?, ?, ?)');
  addTxn.bind('t1', 'u1', 10000, 'income').run();
  addTxn.bind('t2', 'u1', 4000, 'expense').run();
  addTxn.bind('t3', 'u2', 99999, 'income').run();
  const addDebt = db.prepare('INSERT INTO debts (id, user_id, amount, paid_amount, status) VALUES (?, ?, ?, ?, ?)');
  addDebt.bind('d1', 'u1', 1000, 200, 'active').run();
  addDebt.bind('d2', 'u1', 500, 500, 'paid_off').run();
  await db.prepare('INSERT INTO portfolios (id, user_id) VALUES (?, ?)').bind('p1', 'u1').run();
  await db.prepare('INSERT INTO budgets (id, user_id) VALUES (?, ?)').bind('b1', 'u1').run();
});

function request(path: string, token: string | null = TOK, init: RequestInit = {}) {
  const headers: Record<string, string> = { ...(init.headers as Record<string, string> | undefined) };
  if (token) headers.Cookie = `sampada_session=${token}`;
  return router.request(path, { ...init, headers }, {
    DB: db, ALLOWED_ORIGINS: 'http://localhost:5173',
  } as never);
}

describe('GET /snapshot', () => {
  it('sums the user\'s money and derives the four checklist flags', async () => {
    const res = await request('/snapshot');
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({
      money_in: 10000,
      money_out: 4000,
      total_owed: 800,
      checklist: { loans: true, investments: true, insurance: false, budget: true },
      onboarded: false,
      currency_symbol: '₹',
    });
  });

  it('requires a session', async () => {
    expect((await request('/snapshot', null)).status).toBe(401);
  });
});

describe('POST /complete', () => {
  it('marks only the session user onboarded', async () => {
    const res = await request('/complete', TOK, { method: 'POST' });
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ onboarded: true });
    expect((await db.prepare('SELECT onboarded FROM users WHERE id = ?').bind('u1').first<{ onboarded: number }>())!.onboarded).toBe(1);
    expect((await db.prepare('SELECT onboarded FROM users WHERE id = ?').bind('u2').first<{ onboarded: number }>())!.onboarded).toBe(0);
  });
});
