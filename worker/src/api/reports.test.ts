// Reports router characterization tests — wave 4 of task 346.
//
// The response JSON is the contract. Pure service helpers are tested directly;
// the five GET routes are driven through the real Hono router against
// node:sqlite behind a D1 shim, with the clock pinned so date windows are exact.

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { DatabaseSync, StatementSync } from 'node:sqlite';
import router, {
  anomalySeverity, formatAmount, monthlyAmount, periodStartIso, rubyFloat,
} from './reports';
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
CREATE TABLE exchange_rates (
  from_currency TEXT NOT NULL, to_currency TEXT NOT NULL, rate NUMERIC NOT NULL, fetched_at TEXT NOT NULL
);
CREATE TABLE budget_categories (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, name TEXT NOT NULL, active INTEGER DEFAULT 1, color TEXT
);
CREATE TABLE net_worth_snapshots (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, snapshot_date TEXT NOT NULL,
  net_worth NUMERIC, total_assets NUMERIC, total_liabilities NUMERIC,
  currency_code TEXT, breakdown TEXT, created_at TEXT NOT NULL
);
CREATE TABLE debts (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, amount NUMERIC NOT NULL,
  paid_amount NUMERIC NOT NULL DEFAULT 0, emi_amount NUMERIC, status TEXT, category TEXT, currency_code TEXT
);
CREATE TABLE portfolios (id TEXT PRIMARY KEY, user_id TEXT NOT NULL, name TEXT, goal TEXT, created_at TEXT NOT NULL);
CREATE TABLE investments (id TEXT PRIMARY KEY, portfolio_id TEXT NOT NULL, shares NUMERIC, current_price NUMERIC);
CREATE TABLE transactions (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, description TEXT, amount NUMERIC NOT NULL,
  transaction_type TEXT NOT NULL, transaction_date TEXT NOT NULL, currency_code TEXT,
  budget_category_id TEXT, recurring INTEGER DEFAULT 0, account_id TEXT, transfer_account_id TEXT
);
CREATE TABLE recurring_expenses (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, amount NUMERIC NOT NULL,
  frequency TEXT NOT NULL, currency_code TEXT, active INTEGER DEFAULT 1
);
CREATE TABLE dividend_sips (
  id TEXT PRIMARY KEY, portfolio_id TEXT NOT NULL, amount NUMERIC NOT NULL,
  frequency TEXT NOT NULL, currency_code TEXT, status TEXT
);
CREATE TABLE budgets (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, budget_category_id TEXT NOT NULL,
  monthly_limit NUMERIC NOT NULL, period TEXT NOT NULL, currency_code TEXT,
  start_date TEXT, end_date TEXT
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
  // D1 supports both `.all()` on the statement and `.bind(...).all()`;
  // reports.ts uses the unbound form for the global dividend_sips query.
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

const TOK = 'wave4-tok-u1';
let db: D1Database;

function seed(digest: string) {
  db = new D1Database(new DatabaseSync(':memory:'));
  db.exec(SCHEMA);
  const future = new Date(Date.now() + 600_000).toISOString();

  const addUser = db.prepare('INSERT INTO users (id, email, first_name, last_name, avatar_url, onboarded, theme, currency, timezone, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)');
  addUser.bind('u1', 'a@b.c', 'A', 'B', null, 1, null, 'INR', 'IST', '2026-01-01').run();
  addUser.bind('u2', 'c@d.e', 'C', 'D', null, 1, null, 'USD', 'UTC', '2026-01-01').run();
  db.prepare('INSERT INTO sessions (token, user_id, expires_at, revoked_at) VALUES (?, ?, ?, ?)')
    .bind(digest, 'u1', future, null).run();

  db.prepare('INSERT INTO exchange_rates (from_currency, to_currency, rate, fetched_at) VALUES (?, ?, ?, ?)')
    .bind('USD', 'INR', 2, '2026-06-01').run();

  const addCat = db.prepare('INSERT INTO budget_categories (id, user_id, name, active, color) VALUES (?, ?, ?, ?, ?)');
  addCat.bind('c1', 'u1', 'Food', 1, '#f00').run();
  addCat.bind('c2', 'u1', 'Travel', 1, '#0f0').run();
  addCat.bind('c3', 'u1', 'Inactive', 0, '#00f').run();

  const addSnap = db.prepare('INSERT INTO net_worth_snapshots (id, user_id, snapshot_date, net_worth, total_assets, total_liabilities, currency_code, breakdown, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)');
  addSnap.bind('n1', 'u1', '2026-01-01', 500, 600, 100, 'INR', null, '2026-01-01').run();
  addSnap.bind('n2', 'u1', '2026-06-15', 1500, 1800, 300, 'INR', null, '2026-06-15').run();
  addSnap.bind('n3', 'u2', '2026-06-15', 9999, 9999, 0, 'USD', null, '2026-06-15').run();

  const addDebt = db.prepare('INSERT INTO debts (id, user_id, amount, paid_amount, emi_amount, status, category, currency_code) VALUES (?, ?, ?, ?, ?, ?, ?, ?)');
  addDebt.bind('d1', 'u1', 1000, 200, 100, 'active', 'Home', 'INR').run();
  addDebt.bind('d2', 'u1', 500, 500, 0, 'paid_off', 'Home', 'INR').run();

  db.prepare('INSERT INTO portfolios (id, user_id, name, goal, created_at) VALUES (?, ?, ?, ?, ?)')
    .bind('p1', 'u1', 'Core', 'growth', '2026-01-01').run();
  db.prepare('INSERT INTO portfolios (id, user_id, name, goal, created_at) VALUES (?, ?, ?, ?, ?)')
    .bind('p2', 'u2', 'Other', 'income', '2026-01-01').run();
  db.prepare('INSERT INTO investments (id, portfolio_id, shares, current_price) VALUES (?, ?, ?, ?)')
    .bind('i1', 'p1', 10, 100).run();
  db.prepare('INSERT INTO investments (id, portfolio_id, shares, current_price) VALUES (?, ?, ?, ?)')
    .bind('i2', 'p2', 100, 10).run();

  const addTxn = db.prepare('INSERT INTO transactions (id, user_id, description, amount, transaction_type, transaction_date, currency_code, budget_category_id, recurring) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)');
  addTxn.bind('t1', 'u1', 'Salary', 100, 'income', '2026-01-10', 'INR', 'c1', 0).run();
  addTxn.bind('t2', 'u1', 'USD income', 100, 'income', '2026-02-10', 'USD', null, 0).run();
  addTxn.bind('t3', 'u1', 'Food', 50, 'expense', '2026-01-15', 'INR', 'c1', 0).run();
  addTxn.bind('t4', 'u1', 'Travel', 30, 'expense', '2026-02-20', 'INR', 'c2', 0).run();
  addTxn.bind('t5', 'u1', 'Rent income', 20, 'income', '2026-03-01', 'INR', null, 1).run();
  addTxn.bind('t6', 'u2', 'Foreign', 999, 'income', '2026-03-01', 'USD', null, 0).run();

  const addRec = db.prepare('INSERT INTO recurring_expenses (id, user_id, amount, frequency, currency_code, active) VALUES (?, ?, ?, ?, ?, ?)');
  addRec.bind('r1', 'u1', 10, 'weekly', 'INR', 1).run();
  addRec.bind('r2', 'u1', 20, 'monthly', 'USD', 1).run();
  addRec.bind('r3', 'u1', 90, 'quarterly', 'INR', 1).run();
  addRec.bind('r4', 'u1', 120, 'yearly', 'INR', 1).run();
  addRec.bind('r5', 'u1', 5, 'biweekly', 'INR', 1).run();
  addRec.bind('r6', 'u1', 999, 'monthly', 'INR', 0).run();

  const addSip = db.prepare('INSERT INTO dividend_sips (id, portfolio_id, amount, frequency, currency_code, status) VALUES (?, ?, ?, ?, ?, ?)');
  addSip.bind('s1', 'p1', 100, 'monthly', 'INR', 'active').run();
  addSip.bind('s2', 'p2', 50, 'monthly', 'USD', 'active').run();

  db.prepare('INSERT INTO budgets (id, user_id, budget_category_id, monthly_limit, period, currency_code, start_date, end_date) VALUES (?, ?, ?, ?, ?, ?, ?, ?)')
    .bind('b1', 'u1', 'c1', 100, 'monthly', 'INR', null, null).run();
}

// The session lookup hashes the cookie; use the same helper the worker uses.
beforeEach(async () => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date('2026-06-15T12:00:00Z'));
  seed(await sha256Hex(TOK));
});
afterEach(() => vi.useRealTimers());

function request(path: string, token: string | null = TOK) {
  return router.request(path, {
    headers: token ? { Cookie: `sampada_session=${token}` } : {},
  }, { DB: db, ALLOWED_ORIGINS: 'http://localhost:5173' } as never);
}

describe('service helpers', () => {
  it('monthlyAmount mirrors RecurringExpense#monthly_amount', () => {
    expect(monthlyAmount(10, 'weekly')).toBe(43.3);
    expect(monthlyAmount(10, 'monthly')).toBe(10);
    expect(monthlyAmount(10, 'daily')).toBe(10);
    expect(monthlyAmount(90, 'quarterly')).toBe(30);
    expect(monthlyAmount(120, 'yearly')).toBe(10);
    expect(monthlyAmount(10, 'biweekly')).toBe(0);
  });

  it('formatAmount truncates toward zero and prefixes the symbol', () => {
    expect(formatAmount('INR', 1234.9)).toBe('₹1234');
    expect(formatAmount('USD', -5.9)).toBe('$-5');
  });

  it('anomalySeverity uses raw ratio bands and returns 1 with no category spend', () => {
    expect(anomalySeverity(100, 0)).toBe(1);
    expect(anomalySeverity(100, 25)).toBe(9);
    expect(anomalySeverity(100, 40)).toBe(7);
    expect(anomalySeverity(100, 60)).toBe(5);
    expect(anomalySeverity(100, 90)).toBe(3);
  });

  it('periodStartIso clamps to Monday / quarter / year starts', () => {
    expect(periodStartIso('2026-12-12', 'weekly')).toBe('2026-12-07');
    expect(periodStartIso('2026-12-12', 'monthly')).toBe('2026-12-01');
    expect(periodStartIso('2026-12-12', 'quarterly')).toBe('2026-10-01');
    expect(periodStartIso('2026-12-12', 'yearly')).toBe('2026-01-01');
  });

  it('rubyFloat always prints one decimal', () => {
    expect(rubyFloat(100)).toBe('100.0');
    expect(rubyFloat(83.3)).toBe('83.3');
  });
});

describe('GET /annual', () => {
  it('converts grouped currencies, then renders the full Rails report shape', async () => {
    const res = await request('/annual?year=2026');
    expect(res.status).toBe(200);
    const b = await res.json() as Record<string, any>;
    expect(b.year).toBe(2026);
    expect(b.currency_symbol).toBe('₹');
    expect(b.summary).toMatchObject({
      total_income: 320, total_expenses: 80, net_savings: 240, savings_rate: 75,
      start_net_worth: 500, end_net_worth: 1500, net_worth_change: 1000,
    });
    expect(b.monthly_breakdown[0]).toEqual({ month: 'Jan', income: 100, expenses: 50, net: 50 });
    expect(b.monthly_breakdown[1]).toEqual({ month: 'Feb', income: 200, expenses: 30, net: 170 });
    expect(b.monthly_breakdown[2]).toEqual({ month: 'Mar', income: 20, expenses: 0, net: 20 });
    expect(b.categories).toEqual([
      { category: 'Food', total: 150, transaction_count: 2, percentage: 83.3 },
      { category: 'Travel', total: 30, transaction_count: 1, percentage: 16.7 },
    ]);
    expect(b.net_worth_trajectory).toEqual([
      { date: '2026-01-01', net_worth: 500 }, { date: '2026-06-15', net_worth: 1500 },
    ]);
    // by_category counts every debt row, active or paid off (Rails parity).
    expect(b.debts).toEqual({ total: 800, active_count: 1, paid_off: 1, by_category: { Home: 2 } });
    expect(b.investments).toEqual({ total_value: 1000, count: 1, by_goal: { growth: 1 } });
  });

  it('defaults to the current year and zeros an empty one', async () => {
    expect((await (await request('/annual')).json() as { year: number }).year).toBe(2026);
    const empty = await (await request('/annual?year=1999')).json() as Record<string, any>;
    expect(empty.summary.total_income).toBe(0);
    // Active categories still appear with zero totals (LEFT JOIN rows).
    expect(empty.categories).toEqual([
      { category: 'Food', total: 0, transaction_count: 0, percentage: 0 },
      { category: 'Travel', total: 0, transaction_count: 0, percentage: 0 },
    ]);
  });

  it('requires a session', async () => {
    expect((await request('/annual', null)).status).toBe(401);
  });
});

describe('GET /cash_flow_forecast', () => {
  it('annualizes recurring rows, then forecasts with decaying confidence', async () => {
    const res = await request('/cash_flow_forecast?months=3');
    expect(res.status).toBe(200);
    const b = await res.json() as Record<string, any>;
    expect(b.summary).toMatchObject({
      recurring_income: 20, recurring_expenses: 123.3,
      savings_buffer: 240, runway_months: 2, health: 'critical',
    });
    expect(b.summary.monthly_income).toBeCloseTo(53.3333, 4);
    expect(b.summary.monthly_expenses).toBeCloseTo(13.3333, 4);
    expect(b.forecast).toHaveLength(3);
    expect(b.forecast[0]).toEqual({
      month: '2026-07', label: 'Jul 2026', projected_income: 72.8,
      projected_expenses: 136.5, net_cash_flow: -63.7, confidence: 100,
    });
    expect(b.forecast[2].confidence).toBe(84);
  });

  it('months=0 yields an empty forecast', async () => {
    const b = await (await request('/cash_flow_forecast?months=0')).json() as { forecast: unknown[] };
    expect(b.forecast).toEqual([]);
  });
});

describe('GET /cash_flow', () => {
  it('groups a month by category and converts each currency', async () => {
    const b = await (await request('/cash_flow?month=2026-02')).json() as Record<string, any>;
    expect(b).toEqual({
      month: '2026-02', income: 200,
      expenses: [{ category: 'Travel', amount: 30 }], net: 170,
    });
    expect((await (await request('/cash_flow?month=nope')).json() as { month: string }).month).toBe('2026-06');
  });
});

describe('GET /anomalies', () => {
  it('detects an outlier, a spending surge and a budget breach, sorted by severity', async () => {
    db.exec('DELETE FROM transactions');
    const add = db.prepare('INSERT INTO transactions (id, user_id, description, amount, transaction_type, transaction_date, currency_code, budget_category_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?)');
    for (let i = 1; i <= 10; i++) {
      add.bind(`n${i}`, 'u1', 'Small', 10, 'expense', `2026-06-0${i}`, 'INR', 'c1').run();
    }
    add.bind('big', 'u1', 'Laptop', 1000, 'expense', '2026-06-11', 'INR', 'c1').run();
    add.bind('may', 'u1', 'May trip', 100, 'expense', '2026-05-10', 'INR', 'c2').run();

    const b = await (await request('/anomalies')).json() as Record<string, any>;
    expect(b.total_anomalies).toBe(3);
    expect(b.critical).toBe(0);
    expect(b.warnings).toBe(2);
    expect(b.info).toBe(1);
    expect(b.anomalies.map((a: { type: string }) => a.type))
      .toEqual(['spending_surge', 'budget_breach', 'unusual_transaction']);
    expect(b.anomalies[0]).toMatchObject({
      severity: 6, type: 'spending_surge', amount: 1000,
    });
    // Usage is clamped to 100, and `> 100` (not `>=`) picks severity 4.
    expect(b.anomalies[1]).toMatchObject({
      severity: 4, title: 'Food budget nearly exhausted', category: 'Food',
      description: '100.0% used (₹1100 of ₹100)',
    });
    expect(b.anomalies[2]).toMatchObject({ severity: 3, category: 'Food', transaction_id: 'big' });
  });
});

describe('GET /goal_charts', () => {
  it('projects debt, wealth, budget and monthly totals from a persisted snapshot', async () => {
    const b = await (await request('/goal_charts')).json() as Record<string, any>;
    expect(b.debt_free_progress.total_debt).toBe(1000);
    expect(b.debt_free_progress.paid_so_far).toBe(200);
    expect(b.debt_free_progress.remaining).toBe(800);
    expect(b.debt_free_progress.progress_pct).toBe(20);
    expect(b.debt_free_progress.projection).toHaveLength(9);
    expect(b.debt_free_progress.projection[8]).toEqual({
      month: '2027-02', label: 'Feb 2027', remaining: 0, target: 0,
    });
    // The SIP query is deliberately not user-scoped (Rails parity): both
    // users' active SIPs feed every projection.
    expect(b.wealth_growth[0]).toEqual({
      year: 2027, label: '2027', projected: 4170,
      conservative: 4044.9, aggressive: 4253.4,
    });
    expect(b.budget_chart).toEqual([
      { category: 'Food', spent: 0, budgeted: 100, remaining: 100, color: '#f00' },
      { category: 'Travel', spent: 0, budgeted: 0, remaining: 0, color: '#0f0' },
    ]);
    expect(b.income_vs_expenses).toHaveLength(12);
    const jan = b.income_vs_expenses.find((r: { month: string }) => r.month === '2026-01');
    expect(jan).toEqual({ month: '2026-01', label: 'Jan 2026', expenses: 50, income: 100, net: 50 });
  });
});
