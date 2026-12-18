// Investments router characterization tests — wave 3 of task 346.
//
// The response JSON is the contract. The serializer tests pin the projection
// byte for byte; the route tests drive the real Hono router against node:sqlite
// through a D1-compatible shim so validation, tenant scoping and SQL are the
// production code under test (not a copy of it).

import { beforeEach, describe, expect, it } from 'vitest';
import { DatabaseSync, StatementSync } from 'node:sqlite';
import router, { investmentJson, type InvestmentRow } from './investments';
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
CREATE TABLE portfolios (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, goal TEXT, risk_tolerance NUMERIC,
  currency_code TEXT NOT NULL DEFAULT 'INR', user_id TEXT NOT NULL,
  created_at TEXT NOT NULL, updated_at TEXT
);
CREATE TABLE investments (
  id TEXT PRIMARY KEY, portfolio_id TEXT NOT NULL, symbol TEXT, name TEXT,
  investment_type TEXT, exchange TEXT, shares NUMERIC, buy_price NUMERIC,
  current_price NUMERIC, dividend_yield NUMERIC, sector TEXT,
  currency_code TEXT NOT NULL DEFAULT 'INR', instrument_sub_type TEXT,
  rebalance_settings TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
`;

/** node:sqlite takes positional args directly; D1 binds them first. */
class D1Statement {
  constructor(private stmt: StatementSync) {}

  bind(...params: unknown[]) {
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
}

class D1Database {
  constructor(private db: DatabaseSync) {}
  prepare(sql: string) { return new D1Statement(this.db.prepare(sql)); }
  exec(sql: string) { this.db.exec(sql); }
}

let db: D1Database;

const TOK1 = 'wave3-tok-u1';
const TOK2 = 'wave3-tok-u2';

beforeEach(async () => {
  db = new D1Database(new DatabaseSync(':memory:'));
  db.exec(SCHEMA);
  const future = new Date(Date.now() + 600_000).toISOString();

  const addUser = db.prepare('INSERT INTO users (id, email, first_name, last_name, avatar_url, onboarded, theme, currency, timezone, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)');
  addUser.bind('u1', 'alice@example.com', 'Alice', 'A', null, 1, null, 'INR', 'IST', '2026-01-01').run();
  addUser.bind('u2', 'bob@example.com', 'Bob', 'B', null, 1, null, 'USD', 'UTC', '2026-01-01').run();

  const addSession = db.prepare('INSERT INTO sessions (token, user_id, expires_at, revoked_at) VALUES (?, ?, ?, ?)');
  addSession.bind(await sha256Hex(TOK1), 'u1', future, null).run();
  addSession.bind(await sha256Hex(TOK2), 'u2', future, null).run();

  const addPortfolio = db.prepare('INSERT INTO portfolios (id, name, goal, risk_tolerance, currency_code, user_id, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)');
  addPortfolio.bind('p1', 'Core', 'growth', 0.5, 'INR', 'u1', '2026-01-01').run();
  addPortfolio.bind('p2', 'Bob', 'income', 0.3, 'USD', 'u2', '2026-01-01').run();

  const addInvestment = db.prepare(
    `INSERT INTO investments (id, portfolio_id, symbol, name, investment_type, exchange, shares,
       buy_price, current_price, dividend_yield, sector, currency_code, instrument_sub_type,
       rebalance_settings, created_at, updated_at)
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
  );
  addInvestment.bind('i1', 'p1', 'RELIANCE', 'Reliance', 'stock', 'NSE', 10, 1000, 1200, 0.5, 'Tech', 'INR', 'Dividend Growth', null, '2026-01-02', '2026-01-02').run();
  addInvestment.bind('i2', 'p1', 'AAPL', 'Apple', 'stock', 'NASDAQ', 2, 50, 40, null, null, 'USD', 'Dividend Growth', null, '2026-01-01', '2026-01-01').run();
  // u2's row — must never leak into u1's index, updates or deletes.
  addInvestment.bind('i3', 'p2', 'BOB', 'Bobco', 'etf', 'NSE', 5, 10, 11, null, null, 'USD', 'Dividend Growth', null, '2026-01-01', '2026-01-01').run();
});

function request(path: string, token: string | null = TOK1, init: RequestInit = {}) {
  const headers: Record<string, string> = { ...(init.headers as Record<string, string> | undefined) };
  if (token) headers.Cookie = `sampada_session=${token}`;
  return router.request(path, { ...init, headers }, {
    DB: db, ALLOWED_ORIGINS: 'http://localhost:5173',
  } as never);
}

function post(body: unknown, token: string | null = TOK1) {
  return request('/', token, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
}

describe('investmentJson (controller-local projection)', () => {
  it('computes current value, gain/loss and percentage from coerced numbers', () => {
    const row = {
      id: 'i1', portfolio_id: 'p1', symbol: 'RELIANCE', name: 'Reliance',
      shares: 10, buy_price: 1000, current_price: 1200, dividend_yield: 0.5,
      sector: 'Tech', investment_type: 'stock', currency_code: 'INR', exchange: 'NSE',
    } as InvestmentRow;
    expect(investmentJson(row)).toEqual({
      id: 'i1', portfolio_id: 'p1', symbol: 'RELIANCE', name: 'Reliance',
      shares: 10, buy_price: 1000, current_price: 1200,
      current_value: 12000, gain_loss: 2000, gain_loss_pct: 20,
      dividend_yield: 0.5, sector: 'Tech', investment_type: 'stock',
      currency_code: 'INR', currency_symbol: '₹', exchange: 'NSE',
    });
  });

  it('leaves current_value/gain_loss unrounded and rounds the percentage to 2dp', () => {
    const row = {
      id: 'i2', portfolio_id: 'p1', shares: 3, buy_price: 10.01, current_price: 11.11,
      dividend_yield: null, currency_code: 'USD',
    } as InvestmentRow;
    const j = investmentJson(row);
    expect(j.current_value).toBe(33.33);
    expect(j.gain_loss).toBe(3.2999999999999972);
    expect(j.gain_loss_pct).toBe(10.99);
    expect(j.dividend_yield).toBeNull();
    expect(j.currency_symbol).toBe('$');
  });

  it('coerces null money to zero and guards the zero-cost-basis percentage', () => {
    const j = investmentJson({
      id: 'i3', portfolio_id: 'p1', shares: null, buy_price: null, current_price: null,
      dividend_yield: null, currency_code: '', // empty falls back to INR
    } as InvestmentRow);
    expect(j).toMatchObject({
      shares: 0, buy_price: 0, current_price: 0, current_value: 0,
      gain_loss: 0, gain_loss_pct: 0, dividend_yield: null,
      currency_code: 'INR', currency_symbol: '₹',
    });
    // Only a strict null becomes null; a missing field is Number(undefined).
    expect(investmentJson({ id: 'i4', portfolio_id: 'p1' } as InvestmentRow).dividend_yield).toBeNaN();
  });
});

describe('GET /', () => {
  it('returns the session user\'s investments newest-first, serialized', async () => {
    const res = await request('/');
    expect(res.status).toBe(200);
    const body = await res.json() as Array<Record<string, unknown>>;
    expect(body.map((r) => r.id)).toEqual(['i1', 'i2']);
    expect(body[0]).toMatchObject({ current_value: 12000, gain_loss_pct: 20, currency_symbol: '₹' });
    expect(body[1]).toMatchObject({ current_value: 80, gain_loss_pct: -20, currency_symbol: '$' });
  });

  it('does not leak another user\'s investments', async () => {
    const body = await (await request('/', TOK2)).json() as Array<{ id: string }>;
    expect(body.map((r) => r.id)).toEqual(['i3']);
  });

  it('requires a live session', async () => {
    expect((await request('/', null)).status).toBe(401);
  });
});

describe('POST / validation', () => {
  const valid = {
    portfolio_id: 'p1', symbol: 'TCS', name: 'TCS', investment_type: 'stock',
    exchange: 'NSE', instrument_sub_type: 'Dividend Growth', currency_code: 'INR',
    shares: 4, buy_price: 100, current_price: 125, dividend_yield: 1.2, sector: 'Tech',
  };

  it('creates a row and returns the same projection as the index', async () => {
    const res = await post(valid);
    expect(res.status).toBe(201);
    const body = await res.json() as Record<string, unknown>;
    expect(body).toMatchObject({
      symbol: 'TCS', portfolio_id: 'p1', shares: 4, current_value: 500,
      gain_loss: 100, gain_loss_pct: 25, dividend_yield: 1.2, currency_symbol: '₹',
    });
    const stored = await db.prepare('SELECT * FROM investments WHERE id = ?').bind(body.id).first<InvestmentRow>();
    expect(stored!.instrument_sub_type).toBe('Dividend Growth');
    expect(stored!.currency_code).toBe('INR');
  });

  it('accepts a nested investment envelope like the SPA sends', async () => {
    const res = await post({ investment: valid });
    expect(res.status).toBe(201);
    expect((await res.json() as { symbol: string }).symbol).toBe('TCS');
  });

  it('rejects a missing portfolio and a portfolio owned by another user', async () => {
    const missing = await post({ ...valid, portfolio_id: null });
    expect(missing.status).toBe(422);
    expect(await missing.json()).toEqual({ success: false, message: 'Portfolio is required' });

    const foreign = await post({ ...valid, portfolio_id: 'p2' });
    expect(foreign.status).toBe(404);
    expect(await foreign.json()).toEqual({ success: false, message: 'Record not found' });
  });

  it('reports all enum/currency failures in model order', async () => {
    const res = await post({
      portfolio_id: 'p1', investment_type: 'crypto', exchange: '???',
      instrument_sub_type: 'Growth', currency_code: 'XYZ',
    });
    expect(res.status).toBe(422);
    expect(await res.json()).toEqual({
      success: false, message: 'Validation failed', errors: [
        'Investment type is not included in the list',
        'Exchange is not included in the list',
        'Instrument sub type is not included in the list',
        'Currency code is not included in the list',
      ],
    });
  });

  it('characterization: omitting instrument_sub_type defaults to Growth, which validation rejects', async () => {
    const res = await post({ portfolio_id: 'p1', currency_code: 'INR' });
    expect(res.status).toBe(422);
    expect(await res.json()).toEqual({
      success: false, message: 'Validation failed',
      errors: ['Instrument sub type is not included in the list'],
    });
  });
});

describe('PUT /:id', () => {
  it('updates only supplied fields and keeps the rest', async () => {
    const res = await request('/i1', TOK1, {
      method: 'PUT', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ shares: 12, current_price: 130 }),
    });
    expect(res.status).toBe(200);
    const body = await res.json() as Record<string, unknown>;
    expect(body).toMatchObject({ shares: 12, current_price: 130, current_value: 1560, symbol: 'RELIANCE' });
    const stored = await db.prepare('SELECT shares, symbol FROM investments WHERE id = ?').bind('i1').first();
    expect(stored).toEqual({ shares: 12, symbol: 'RELIANCE' });
  });

  it('cannot update another user\'s investment', async () => {
    const res = await request('/i3', TOK1, {
      method: 'PUT', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ shares: 999 }),
    });
    expect(res.status).toBe(404);
    expect(await res.json()).toEqual({ success: false, message: 'Record not found' });
  });

  it('characterization: a stored Growth subtype fails validation on any update', async () => {
    await db.prepare('UPDATE investments SET instrument_sub_type = ? WHERE id = ?').bind('Growth', 'i1').run();
    const res = await request('/i1', TOK1, {
      method: 'PUT', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ shares: 20 }),
    });
    expect(res.status).toBe(422);
    expect(await res.json()).toEqual({
      success: false, message: 'Validation failed',
      errors: ['Instrument sub type is not included in the list'],
    });
  });
});

describe('DELETE /:id', () => {
  it('deletes the session user\'s row with the envelope the SPA reads', async () => {
    const res = await request('/i1', TOK1, { method: 'DELETE' });
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ message: 'Investment deleted' });
    expect(await db.prepare('SELECT id FROM investments WHERE id = ?').bind('i1').first()).toBeNull();
  });

  it('reports not found for another user\'s row without deleting it', async () => {
    const res = await request('/i3', TOK1, { method: 'DELETE' });
    expect(res.status).toBe(404);
    expect(await res.json()).toEqual({ success: false, message: 'Record not found' });
    expect(await db.prepare('SELECT id FROM investments WHERE id = ?').bind('i3').first()).not.toBeNull();
  });
});
