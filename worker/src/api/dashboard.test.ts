// Dashboard router characterization tests — wave 4 of task 346.
//
// Both routes are pure aggregations over D1, so the real Hono router is driven
// against node:sqlite through a D1 shim. Totals and envelopes are the contract.

import { beforeEach, describe, expect, it } from 'vitest';
import { DatabaseSync, StatementSync } from 'node:sqlite';
import { dashboard } from './dashboard';
import { sha256Hex } from '../session';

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
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, amount NUMERIC NOT NULL,
  paid_amount NUMERIC NOT NULL DEFAULT 0, emi_amount NUMERIC,
  status TEXT NOT NULL, created_at TEXT NOT NULL
);
CREATE TABLE portfolios (id TEXT PRIMARY KEY, user_id TEXT NOT NULL, name TEXT, created_at TEXT NOT NULL);
CREATE TABLE investments (id TEXT PRIMARY KEY, portfolio_id TEXT NOT NULL, shares NUMERIC, current_price NUMERIC);
CREATE TABLE recurring_expenses (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, amount NUMERIC NOT NULL,
  frequency TEXT NOT NULL, active INTEGER DEFAULT 1
);
CREATE TABLE dividend_sips (id TEXT PRIMARY KEY, portfolio_id TEXT NOT NULL, status TEXT);
CREATE TABLE notifications (id TEXT PRIMARY KEY, user_id TEXT NOT NULL, read INTEGER DEFAULT 0, created_at TEXT NOT NULL);
CREATE TABLE journeys (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, zero_day_target TEXT,
  wealth_score NUMERIC, monthly_sip_goal NUMERIC, created_at TEXT NOT NULL
);
CREATE TABLE net_worth_snapshots (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, snapshot_date TEXT NOT NULL,
  net_worth NUMERIC, total_assets NUMERIC, total_liabilities NUMERIC,
  currency_code TEXT
);
CREATE TABLE accounts (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, name TEXT NOT NULL,
  account_type TEXT NOT NULL, currency_code TEXT NOT NULL,
  opening_balance NUMERIC NOT NULL, archived_at TEXT,
  created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE TABLE transactions (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, amount NUMERIC NOT NULL,
  transaction_type TEXT NOT NULL, account_id TEXT, transfer_account_id TEXT
);
`;

class D1Statement {
  constructor(private stmt: StatementSync) {}
  private bound(...params: unknown[]) {
    const p = params;
    return {
      first: async <T>() => (this.stmt.get(...p) as T | undefined) ?? null,
      all: async <T>() => ({ results: this.stmt.all(...p) as T[] }),
      run: async () => {
        const changes = Number(this.stmt.run(...p).changes);
        return { changes, meta: { changes } };
      },
    };
  }
  bind(...params: unknown[]) { return this.bound(...params); }
  first<T>() { return this.bound().first<T>(); }
  all<T>() { return this.bound().all<T>(); }
  run() { return this.bound().run(); }
}

class D1Database {
  constructor(private db: DatabaseSync) {}
  prepare(sql: string) { return new D1Statement(this.db.prepare(sql)); }
  exec(sql: string) { this.db.exec(sql); }
}

const TOK = 'wave4-dashboard-tok';
let db: D1Database;

beforeEach(async () => {
  db = new D1Database(new DatabaseSync(':memory:'));
  db.exec(SCHEMA);
  const future = new Date(Date.now() + 600_000).toISOString();
  const digest = await sha256Hex(TOK);

  const addUser = db.prepare('INSERT INTO users (id, email, first_name, last_name, avatar_url, onboarded, theme, currency, timezone, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)');
  addUser.bind('u1', 'a@b.c', 'A', 'B', null, 1, null, 'INR', 'IST', '2026-01-01').run();
  addUser.bind('u2', 'c@d.e', 'C', 'D', null, 1, null, 'USD', 'UTC', '2026-01-01').run();
  db.prepare('INSERT INTO sessions (token, user_id, expires_at, revoked_at) VALUES (?, ?, ?, ?)')
    .bind(digest, 'u1', future, null).run();

  const addDebt = db.prepare('INSERT INTO debts (id, user_id, amount, paid_amount, emi_amount, status, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)');
  addDebt.bind('d1', 'u1', 1000, 200, 100, 'active', '2026-01-01').run();
  addDebt.bind('d2', 'u1', 500, 500, 0, 'paid_off', '2026-01-02').run();
  addDebt.bind('d3', 'u1', 200, 50, 50, 'active', '2026-01-03').run();
  addDebt.bind('d4', 'u2', 9999, 0, 99, 'active', '2026-01-01').run();

  const addPortfolio = db.prepare('INSERT INTO portfolios (id, user_id, name, created_at) VALUES (?, ?, ?, ?)');
  addPortfolio.bind('p1', 'u1', 'Core', '2026-01-01').run();
  addPortfolio.bind('p2', 'u1', 'Side', '2026-01-02').run();
  addPortfolio.bind('p3', 'u2', 'Foreign', '2026-01-01').run();
  const addInvestment = db.prepare('INSERT INTO investments (id, portfolio_id, shares, current_price) VALUES (?, ?, ?, ?)');
  addInvestment.bind('i1', 'p1', 10, 100).run();
  addInvestment.bind('i2', 'p2', 5, 50).run();
  addInvestment.bind('i3', 'p3', 100, 10).run();

  const addRec = db.prepare('INSERT INTO recurring_expenses (id, user_id, amount, frequency, active) VALUES (?, ?, ?, ?, ?)');
  addRec.bind('r1', 'u1', 10, 'weekly', 1).run();
  addRec.bind('r2', 'u1', 20, 'monthly', 1).run();
  addRec.bind('r3', 'u1', 90, 'quarterly', 1).run();
  addRec.bind('r4', 'u1', 120, 'yearly', 1).run();
  addRec.bind('r5', 'u1', 5, 'oneoff', 1).run(); // dashboard CASE keeps ELSE amount
  addRec.bind('r6', 'u1', 999, 'monthly', 0).run();
  addRec.bind('r7', 'u2', 888, 'monthly', 1).run();

  const addSip = db.prepare('INSERT INTO dividend_sips (id, portfolio_id, status) VALUES (?, ?, ?)');
  addSip.bind('s1', 'p1', 'active').run();
  addSip.bind('s2', 'p1', 'paused').run();
  addSip.bind('s3', 'p3', 'active').run();

  const addNotif = db.prepare('INSERT INTO notifications (id, user_id, read, created_at) VALUES (?, ?, ?, ?)');
  addNotif.bind('n1', 'u1', 0, '2026-01-01').run();
  addNotif.bind('n2', 'u1', 0, '2026-01-02').run();
  addNotif.bind('n3', 'u1', 1, '2026-01-03').run();
  addNotif.bind('n4', 'u2', 0, '2026-01-01').run();

  const addJourney = db.prepare('INSERT INTO journeys (id, user_id, zero_day_target, wealth_score, monthly_sip_goal, created_at) VALUES (?, ?, ?, ?, ?, ?)');
  addJourney.bind('j1', 'u1', '2028-01-01', 72, 5000, '2026-01-01').run();
  addJourney.bind('j2', 'u1', '2029-01-01', 99, 9000, '2026-06-01').run();
  addJourney.bind('j3', 'u2', '2030-01-01', 10, 100, '2026-01-01').run();

  const addSnap = db.prepare('INSERT INTO net_worth_snapshots (id, user_id, snapshot_date, net_worth, total_assets, total_liabilities, currency_code) VALUES (?, ?, ?, ?, ?, ?, ?)');
  for (let i = 1; i <= 13; i++) {
    const date = `2026-01-${String(i).padStart(2, '0')}`;
    addSnap.bind(`sn${i}`, 'u1', date, i * 100, i * 120, i * 20, 'INR').run();
  }
  addSnap.bind('snF', 'u2', '2026-01-14', 9999, 9999, 0, 'USD').run();

  const addAccount = db.prepare('INSERT INTO accounts (id, user_id, name, account_type, currency_code, opening_balance, archived_at, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)');
  addAccount.bind('a1', 'u1', 'Bank', 'bank', 'INR', 1000, null, '2026-01-01', '2026-01-01').run();
  addAccount.bind('a2', 'u1', 'Cash', 'cash', 'INR', 500, null, '2026-01-02', '2026-01-02').run();
  addAccount.bind('a3', 'u1', 'Closed', 'bank', 'INR', 900, '2026-02-01', '2026-01-03', '2026-02-01').run();
  addAccount.bind('a4', 'u2', 'Foreign', 'bank', 'USD', 777, null, '2026-01-01', '2026-01-01').run();

  const addTxn = db.prepare('INSERT INTO transactions (id, user_id, amount, transaction_type, account_id, transfer_account_id) VALUES (?, ?, ?, ?, ?, ?)');
  addTxn.bind('t1', 'u1', 200, 'income', 'a1', null).run();
  addTxn.bind('t2', 'u1', 50, 'expense', 'a1', null).run();
  addTxn.bind('t3', 'u1', 100, 'transfer', 'a1', 'a2').run();
  addTxn.bind('t4', 'u1', 30, 'income', 'a2', null).run();
  addTxn.bind('t5', 'u2', 500, 'income', 'a4', null).run();
});

function request(path: string, token: string | null = TOK) {
  return dashboard.request(path, {
    headers: token ? { Cookie: `sampada_session=${token}` } : {},
  }, { DB: db, ALLOWED_ORIGINS: 'http://localhost:5173' } as never);
}

describe('GET /', () => {
  it('aggregates debts, holdings, cash, expenses and counts for the session user', async () => {
    const res = await request('/');
    expect(res.status).toBe(200);
    const b = await res.json() as Record<string, any>;
    expect(b).toMatchObject({
      total_debt: 950,
      total_investments: 1250,
      total_cash: 1680,
      monthly_expenses: 108.3,
      net_worth: 1980,
      debt_free_date: '2028-01-01',
      wealth_score: 72,
      portfolio_count: 2,
      debt_count: 2,
      sip_count: 1,
      unread_notifications: 2,
      base_currency: 'INR',
      currency_symbol: '₹',
    });
    expect(b.recent_snapshots).toHaveLength(12);
    expect(b.recent_snapshots[0]).toEqual({
      date: '2026-01-13', net_worth: 1300, total_assets: 1560,
      total_liabilities: 260, currency_code: 'INR',
    });
  });

  it('requires a session', async () => {
    expect((await request('/', null)).status).toBe(401);
  });
});

describe('GET /projection', () => {
  it('returns 60 months of linear debt payoff and SIP accumulation', async () => {
    const res = await request('/projection');
    expect(res.status).toBe(200);
    const b = await res.json() as { projection: Array<Record<string, number>> };
    expect(b.projection).toHaveLength(60);
    expect(b.projection[0]).toEqual({ month: 1, debt: 800, investments: 5000, net_worth: 4200 });
    expect(b.projection[5]).toEqual({ month: 6, debt: 50, investments: 30000, net_worth: 29950 });
    expect(b.projection[6]).toEqual({ month: 7, debt: 0, investments: 35000, net_worth: 35000 });
    expect(b.projection[59]).toEqual({ month: 60, debt: 0, investments: 300000, net_worth: 300000 });
  });

  it('handles a user with no journey or debts', async () => {
    db.exec('DELETE FROM journeys; DELETE FROM debts;');
    const b = await (await request('/projection')).json() as { projection: Array<Record<string, number>> };
    expect(b.projection[0]).toEqual({ month: 1, debt: 0, investments: 0, net_worth: 0 });
    expect(b.projection[59].investments).toBe(0);
  });
});
