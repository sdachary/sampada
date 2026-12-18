// Recurring detection router characterization tests — wave 5 of task 346.

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import router, {
  frequencyFit, median, normalizeMerchant, parseSuggestions, stdDev,
} from './recurring_detection';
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
CREATE TABLE settings (
  id TEXT PRIMARY KEY, key TEXT NOT NULL, value TEXT, user_id TEXT NOT NULL,
  created_at TEXT NOT NULL, updated_at TEXT
);
CREATE TABLE transactions (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, merchant TEXT, description TEXT,
  amount NUMERIC, transaction_date TEXT NOT NULL, transaction_type TEXT NOT NULL,
  recurring_expense_id TEXT, recurring INTEGER DEFAULT 0, recurring_frequency TEXT,
  updated_at TEXT
);
CREATE TABLE recurring_detections (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, suggestions TEXT, result_version TEXT NOT NULL,
  created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE TABLE recurring_expenses (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, name TEXT NOT NULL, amount NUMERIC,
  frequency TEXT NOT NULL, next_due_date TEXT, category TEXT, auto_debit INTEGER,
  active INTEGER, currency_code TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT
);
`;

const TOK1 = 'wave5-detect-tok-u1';
const TOK2 = 'wave5-detect-tok-u2';
const RESULT_VERSION = 'v1';
let db: D1Database;

const pending = (suggestions?: unknown[]): unknown[] => suggestions ?? [{
  merchant_norm: 'swiggy', name: 'Swiggy', amount_avg: 100, amount_sd: 0,
  frequency: 'monthly', next_due_date: '2026-06-01',
  example_tx_ids: ['d1', 'd2', 'd3'], confidence: 0.945, status: 'pending',
}];

beforeEach(async () => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date('2026-06-15T12:00:00Z'));
  db = openD1(SCHEMA);
  const addUser = db.prepare('INSERT INTO users (id, email, first_name, last_name, avatar_url, onboarded, theme, currency, timezone, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)');
  addUser.bind('u1', 'a@b.c', 'A', 'B', null, 1, null, 'INR', 'IST', '2026-01-01').run();
  addUser.bind('u2', 'c@d.e', 'C', 'D', null, 1, null, 'USD', 'UTC', '2026-01-01').run();
  await seedSession(db, TOK1, 'u1');
  await seedSession(db, TOK2, 'u2');
});
afterEach(() => vi.useRealTimers());

async function addDetection(suggestions: unknown, version = RESULT_VERSION, userId = 'u1') {
  await db.prepare('INSERT INTO recurring_detections (id, user_id, suggestions, result_version, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?)')
    .bind(`det-${userId}-${version}`, userId, JSON.stringify(suggestions), version, '2026-06-01', '2026-06-01').run();
}

async function addTxn(id: string, userId: string, merchant: string, date: string, amount = 100) {
  await db.prepare('INSERT INTO transactions (id, user_id, merchant, description, amount, transaction_date, transaction_type) VALUES (?, ?, ?, ?, ?, ?, ?)')
    .bind(id, userId, merchant, merchant, amount, date, 'expense').run();
}

function request(path: string, token: string | null = TOK1, init: RequestInit = {}) {
  const headers: Record<string, string> = { ...(init.headers as Record<string, string> | undefined) };
  if (token) headers.Cookie = `sampada_session=${token}`;
  return router.request(path, { ...init, headers }, {
    DB: db, ALLOWED_ORIGINS: 'http://localhost:5173',
  } as never);
}

function post(body: unknown, token: string | null = TOK1) {
  return request('/', token, {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
  });
}

function put(idx: string, body: unknown, token: string | null = TOK1) {
  return request(`/${idx}`, token, {
    method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
  });
}

describe('service helpers', () => {
  it('normalizes merchant names like the Ruby pipeline', () => {
    expect(normalizeMerchant('  SWIGGY!! ')).toBe('swiggy');
    expect(normalizeMerchant('Amazon-123')).toBe('amazon');
    expect(normalizeMerchant(null)).toBe('');
  });

  it('computes population median and stddev', () => {
    expect(median([3, 1, 2])).toBe(2);
    expect(median([1, 2, 3, 4])).toBe(2.5);
    expect(median([])).toBe(0);
    expect(stdDev([2, 4, 4, 4, 5, 5, 7, 9])).toBe(2);
  });

  it('fits gaps to a band with a 0.5 floor', () => {
    const monthly = { min: 28, max: 32, nominal: 30 };
    expect(frequencyFit(30, monthly)).toBe(1);
    expect(frequencyFit(32, monthly)).toBe(0.5);
    expect(frequencyFit(10, { min: 0, max: 2, nominal: 1 })).toBe(0.5);
  });

  it('parses only JSON arrays of suggestions', () => {
    expect(parseSuggestions(null)).toEqual([]);
    expect(parseSuggestions('{"status":"pending"}')).toEqual([]);
    expect(parseSuggestions('not json')).toEqual([]);
    expect(parseSuggestions('[{"status":"pending"}]')).toEqual([{ status: 'pending' }]);
  });
});

describe('GET /', () => {
  it('returns empty state with no detection', async () => {
    expect(await (await request('/')).json()).toEqual({ suggestions: [], detection: null });
  });

  it('returns the v1 detection meta and ignores other result versions', async () => {
    await addDetection(pending());
    await addDetection(pending([{ status: 'old' }]), 'v0');
    const b = await (await request('/')).json() as Record<string, any>;
    expect(b.suggestions).toHaveLength(1);
    expect(b.detection).toEqual({ id: 'det-u1-v1', result_version: 'v1', updated_at: '2026-06-01' });
  });

  it('scopes the detection to the session user', async () => {
    await addDetection(pending(), RESULT_VERSION, 'u2');
    expect(await (await request('/')).json()).toEqual({ suggestions: [], detection: null });
  });
});

describe('POST /', () => {
  it('is gated by the recurring_detection feature flag', async () => {
    await db.prepare('INSERT INTO settings (id, key, value, user_id, created_at) VALUES (?, ?, ?, ?, ?)')
      .bind('s1', 'recurring_detection_enabled', 'off', 'u1', '2026-01-01').run();
    const res = await post({});
    expect(res.status).toBe(501);
    expect(await res.json()).toEqual({ success: false, message: 'Recurring detection is not enabled' });
  });

  it('detects a monthly merchant from three regular expenses in the lookback', async () => {
    await addTxn('d1', 'u1', 'Swiggy', '2026-03-01');
    await addTxn('d2', 'u1', 'Swiggy', '2026-04-01');
    await addTxn('d3', 'u1', 'Swiggy', '2026-05-01');
    await addTxn('f1', 'u2', 'Swiggy', '2026-03-01'); // foreign user
    await addTxn('rare1', 'u1', 'Cab', '2026-03-01'); // below MIN_OCCURRENCES
    await addTxn('rare2', 'u1', 'Cab', '2026-04-01');

    const res = await post({});
    expect(res.status).toBe(200);
    const b = await (await request('/')).json() as Record<string, any>;
    expect(b.suggestions).toEqual([{
      merchant_norm: 'swiggy', name: 'Swiggy', amount_avg: 100, amount_sd: 0,
      frequency: 'monthly', next_due_date: '2026-06-01',
      example_tx_ids: ['d1', 'd2', 'd3'], confidence: 0.945, status: 'pending',
    }]);
  });

  it('blocks a re-detect while suggestions are pending, unless forced', async () => {
    await addDetection(pending());
    const blocked = await post({});
    expect(blocked.status).toBe(409);
    const body = await blocked.json() as Record<string, any>;
    expect(body.message).toBe('Suggestions are still pending review');
    expect(body.errors.suggestions).toHaveLength(1);

    const forced = await post({ force: 'true' });
    expect(forced.status).toBe(200);
    expect(await (await request('/')).json() as Record<string, any>).toMatchObject({ suggestions: [] });
  });
});

describe('PUT /:idx (review)', () => {
  beforeEach(async () => {
    await addDetection(pending());
    await addTxn('d1', 'u1', 'Swiggy', '2026-03-01');
    await addTxn('d2', 'u1', 'Swiggy', '2026-04-01');
    await addTxn('d3', 'u1', 'Swiggy', '2026-05-01');
  });

  it('accepts a suggestion, creates the expense and links the example transactions', async () => {
    const res = await put('0', { status: 'accepted' });
    expect(res.status).toBe(200);
    const b = await (await res.json()) as Record<string, any>;
    expect(b.suggestion.status).toBe('accepted');
    expect(b.recurring_expense).toEqual({
      id: b.recurring_expense.id, name: 'Swiggy', amount: 100,
      frequency: 'monthly', next_due_date: '2026-06-01',
    });
    const linked = await db.prepare('SELECT COUNT(*) AS n FROM transactions WHERE recurring_expense_id = ? AND recurring = 1 AND recurring_frequency = ?')
      .bind(b.recurring_expense.id, 'monthly').first<{ n: number }>();
    expect(linked!.n).toBe(3);
  });

  it('rejects without creating an expense', async () => {
    const res = await put('0', { status: 'rejected' });
    expect(res.status).toBe(200);
    expect((await res.json() as { suggestion: { status: string }; recurring_expense: unknown }))
      .toMatchObject({ suggestion: { status: 'rejected' }, recurring_expense: null });
    expect(await db.prepare('SELECT id FROM recurring_expenses').all()).toEqual({ results: [] });
  });

  it('applies edited fields to both the suggestion and the created expense', async () => {
    const res = await put('0', { status: 'edited', name: 'Swiggy Plus', amount: 150, frequency: 'weekly' });
    expect(res.status).toBe(200);
    const b = await (await res.json()) as Record<string, any>;
    expect(b.suggestion).toMatchObject({ status: 'accepted', name: 'Swiggy Plus', amount_avg: 150, frequency: 'weekly' });
    expect(b.recurring_expense).toMatchObject({ name: 'Swiggy Plus', amount: 150, frequency: 'weekly' });
  });

  it('rejects bad status, bad index, and a second review', async () => {
    expect((await put('0', { status: 'maybe' })).status).toBe(422);
    expect((await put('9', { status: 'accepted' })).status).toBe(404);
    await put('0', { status: 'rejected' });
    expect((await put('0', { status: 'accepted' })).status).toBe(409);
  });

  it('404s when there is no detection', async () => {
    db.exec('DELETE FROM recurring_detections');
    expect((await put('0', { status: 'accepted' })).status).toBe(404);
  });
});
