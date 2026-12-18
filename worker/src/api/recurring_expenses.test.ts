// Recurring expenses router characterization tests — wave 5 of task 346.

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import router, { expenseJson, monthlyAmount, type RecurringExpenseRow } from './recurring_expenses';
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
CREATE TABLE recurring_expenses (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, name TEXT NOT NULL, amount NUMERIC,
  frequency TEXT NOT NULL, next_due_date TEXT, category TEXT, auto_debit INTEGER,
  active INTEGER, notes TEXT, currency_code TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT
);
`;

const TOK1 = 'wave5-rec-tok-u1';
const TOK2 = 'wave5-rec-tok-u2';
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

  const add = db.prepare('INSERT INTO recurring_expenses (id, user_id, name, amount, frequency, next_due_date, category, auto_debit, active, notes, currency_code, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)');
  add.bind('e1', 'u1', 'Netflix', 500, 'monthly', '2026-06-25', 'Entertainment', 1, 1, null, 'INR', '2026-01-02', '2026-01-02').run();
  add.bind('e2', 'u1', 'Gym', 1000, 'quarterly', '2026-07-01', null, 0, 0, 'notes', 'USD', '2026-01-01', '2026-01-01').run();
  add.bind('e3', 'u2', 'Foreign', 10, 'weekly', null, null, 0, 1, null, 'USD', '2026-01-01', '2026-01-01').run();
});
afterEach(() => vi.useRealTimers());

function request(path: string, token: string | null = TOK1, init: RequestInit = {}) {
  const headers: Record<string, string> = { ...(init.headers as Record<string, string> | undefined) };
  if (token) headers.Cookie = `sampada_session=${token}`;
  return router.request(path, { ...init, headers }, {
    DB: db, ALLOWED_ORIGINS: 'http://localhost:5173',
  } as never);
}

function jsonRequest(path: string, method: string, body: unknown, token: string | null = TOK1) {
  return request(path, token, {
    method, headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
  });
}

describe('expenseJson / monthlyAmount', () => {
  it('annualizes frequencies with Rails defaults', () => {
    expect(monthlyAmount(10, 'weekly')).toBe(43.3);
    expect(monthlyAmount(10, 'daily')).toBe(10);
    expect(monthlyAmount(90, 'quarterly')).toBe(30);
    expect(monthlyAmount(120, 'yearly')).toBe(10);
    expect(monthlyAmount(10, 'biweekly')).toBe(10); // differs from reports' 0
  });

  it('projects flags, days-to-due and currency from the row', async () => {
    const e = await db.prepare('SELECT * FROM recurring_expenses WHERE id = ?').bind('e1').first<RecurringExpenseRow>();
    expect(expenseJson(e!)).toEqual({
      id: 'e1', name: 'Netflix', amount: 500, frequency: 'monthly',
      next_due_date: '2026-06-25', next_due_days: 10, monthly_amount: 500,
      category: 'Entertainment', auto_debit: true, active: true, notes: null,
      created_at: '2026-01-02', currency_code: 'INR', currency_symbol: '₹',
    });
    const e2 = await db.prepare('SELECT * FROM recurring_expenses WHERE id = ?').bind('e2').first<RecurringExpenseRow>();
    expect(expenseJson(e2!)).toMatchObject({
      next_due_days: 16, monthly_amount: 333.3333333333333,
      auto_debit: false, active: false, currency_symbol: '$',
    });
  });
});

describe('GET routes', () => {
  it('indexes and calendars the session user newest-first', async () => {
    const index = await (await request('/')).json() as Array<{ id: string }>;
    expect(index.map((e) => e.id)).toEqual(['e1', 'e2']);
    const calendar = await (await request('/calendar')).json() as { expenses: Array<{ id: string }> };
    expect(calendar.expenses.map((e) => e.id)).toEqual(['e1', 'e2']);
  });

  it('shows one expense and its single-item calendar', async () => {
    expect((await (await request('/e1')).json() as { id: string }).id).toBe('e1');
    const cal = await (await request('/e1/calendar')).json() as { expenses: Array<{ id: string }> };
    expect(cal.expenses.map((e) => e.id)).toEqual(['e1']);
  });

  it('scopes every read to the session user', async () => {
    expect((await request('/e3')).status).toBe(404);
    expect((await request('/e3/calendar')).status).toBe(404);
    const foreign = await (await request('/', TOK2)).json() as Array<{ id: string }>;
    expect(foreign.map((e) => e.id)).toEqual(['e3']);
    expect((await request('/', null)).status).toBe(401);
  });
});

describe('POST /', () => {
  const valid = {
    name: 'Spotify', amount: 119, frequency: 'monthly', next_due_date: '2026-07-01',
    category: 'Music', auto_debit: true, currency_code: 'USD',
  };

  it('creates with defaults and returns the projection', async () => {
    const res = await jsonRequest('/', 'POST', valid);
    expect(res.status).toBe(201);
    expect(await res.json()).toMatchObject({
      name: 'Spotify', amount: 119, monthly_amount: 119, next_due_days: 16,
      category: 'Music', auto_debit: true, active: true,
      currency_code: 'USD', currency_symbol: '$',
    });
  });

  it('accepts the nested envelope', async () => {
    const res = await jsonRequest('/', 'POST', { recurring_expense: valid });
    expect(res.status).toBe(201);
  });

  it('reports validation errors in model order', async () => {
    const res = await jsonRequest('/', 'POST', { name: '', amount: 0, frequency: 'biweekly' });
    expect(res.status).toBe(422);
    expect(await res.json()).toEqual({
      success: false, message: 'Validation failed', errors: [
        "Name can't be blank", 'Frequency is not included in the list', 'Amount must be greater than 0',
      ],
    });
    const blank = await jsonRequest('/', 'POST', { name: 'X' });
    expect((await blank.json() as { errors: string[] }).errors)
      .toEqual(["Amount can't be blank", "Frequency can't be blank"]);
  });
});

describe('PUT /:id and DELETE /:id', () => {
  it('updates only supplied keys and keeps the rest', async () => {
    const res = await jsonRequest('/e1', 'PUT', { amount: 600, active: false });
    expect(res.status).toBe(200);
    expect(await res.json()).toMatchObject({ amount: 600, active: false, name: 'Netflix', frequency: 'monthly' });
  });

  it('rejects a patch that invalidates the merged row', async () => {
    const res = await jsonRequest('/e1', 'PUT', { frequency: 'biweekly' });
    expect(res.status).toBe(422);
    expect((await res.json() as { errors: string[] }).errors)
      .toEqual(['Frequency is not included in the list']);
  });

  it('deletes only the session user\'s row with 204', async () => {
    expect((await request('/e1', TOK1, { method: 'DELETE' })).status).toBe(204);
    expect(await db.prepare('SELECT id FROM recurring_expenses WHERE id = ?').bind('e1').first()).toBeNull();
    expect((await request('/e3', TOK1, { method: 'DELETE' })).status).toBe(404);
    expect((await request('/e2', TOK2, { method: 'DELETE' })).status).toBe(404);
  });
});
