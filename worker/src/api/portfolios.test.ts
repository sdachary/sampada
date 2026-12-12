// Router/SQL characterization below the pure-function tests drives the real
// Hono router against node:sqlite through a D1-compatible shim.

import { beforeEach, describe, expect, it } from 'vitest';
import { DatabaseSync, StatementSync } from 'node:sqlite';
import router, { configCandidate, normalizeImportRow, optimizeAllocation, parseInvestmentCsv, toHoldingPosition, validateConfig, validateImportRow } from './portfolios';
import type { ConfigRow, InvRow } from './portfolios';
import { sha256Hex } from '../session';

describe('optimizeAllocation', () => {
  it('falls back to one equal weight for a single asset (Rails default_allocation)', () => {
    expect(optimizeAllocation([{ symbol: 'AAA', expected_return: 0.02, volatility: 0.2 }], 0.5))
      .toEqual({ optimal_weights: [{ asset: 'AAA', weight: 1 }] });
  });

  it('weights by risk tolerance and derives return/volatility from rounded weights', () => {
    const r = optimizeAllocation([
      { symbol: 'AAA', expected_return: 0.10, volatility: 0.20 },
      { symbol: 'BBB', expected_return: 0.04, volatility: 0.10 },
    ], 0.5);
    // cost = return*(1-risk) + vol*risk => 0.15 / 0.07 => 0.6818 / 0.3182.
    expect(r.optimal_weights).toEqual([
      { asset: 'AAA', weight: 0.6818 }, { asset: 'BBB', weight: 0.3182 },
    ]);
    expect(r.volatility).toBe(0.14);
    expect(r.expected_return).toBeCloseTo(0.080908, 10);
    expect(r.sharpe_ratio).toBe(0.22);
  });
});

describe('config defaults and validation', () => {
  it('applies Rails defaults and keeps unknown keys out', () => {
    const c = configCandidate(null, { contribution: '5000', unknown: 1 });
    expect(c.contribution).toBe(5000);
    expect(c.target_mode).toBe('equal');
    expect(c.max_orders).toBe(8);
    expect(validateConfig(c)).toEqual([]);
  });

  it('rejects both-zero ratios, bad target mode and out-of-range weights in model order', () => {
    const c: ConfigRow = { ...configCandidate(null, {}), dividend_ratio: 0, growth_ratio: 0, target_mode: 'nope', max_position_weight: 2 };
    expect(validateConfig(c)).toEqual([
      'At least one of dividend_ratio or growth_ratio must be greater than zero',
      'Target mode is not included in the list',
      'Max position weight must be less than or equal to 1',
    ]);
  });

  it('carries the income-engine knobs and rejects a bad allocation method', () => {
    const c = configCandidate(null, { monthly_fixed_expenses: '50000', allocation_method: 'TARGET_DRIFT' });
    expect(c.monthly_fixed_expenses).toBe(50000);
    expect(c.allocation_method).toBe('TARGET_DRIFT');
    expect(validateConfig(c)).toEqual([]);

    const bad = configCandidate(null, { allocation_method: 'WHATEVER' });
    expect(validateConfig(bad)).toEqual(['Allocation method is not included in the list']);

    const negative = configCandidate(null, { monthly_fixed_expenses: -1 });
    expect(validateConfig(negative)).toEqual(['Monthly fixed expenses must be greater than or equal to 0']);
  });
});

describe('CSV import', () => {
  it('warns in Rails order and normalizes valid rows', () => {
    const csv = 'symbol,shares,buy_price,name,investment_type,target_weight,conviction\n'
      + 'reliance,10,1200,Reliance,STOCK,0.3,true\n'
      + ',5,100\n';
    const { rows, warnings } = parseInvestmentCsv(csv);
    expect(warnings).toEqual([{
      // CSV::Row#to_h keeps every header; missing trailing cells are nil.
      row: { symbol: '', shares: '5', buy_price: '100', name: null, investment_type: null, target_weight: null, conviction: null },
      errors: ['Symbol required'],
    }]);
    expect(rows[0]).toEqual({
      symbol: 'RELIANCE', name: 'Reliance', shares: 10, buy_price: 1200,
      investment_type: 'stock', exchange: 'NSE', sector: null, currency_code: 'INR',
      current_price: null, dividend_yield: null, instrument_sub_type: null,
      rebalance_settings: { conviction: true, paused: false, targetWeight: 0.3 },
    });
    expect(validateImportRow({ symbol: 'A', shares: '-1', buy_price: '' })).toEqual([
      'Shares must be a positive number', 'Buy price required',
    ]);
  });

  it('capitalizes instrument subtype in Ruby style', () => {
    expect(normalizeImportRow({ symbol: 'a', shares: '1', buy_price: '2', instrument_sub_type: 'DIVIDEND' }).instrument_sub_type)
      .toBe('Dividend');
  });
});

describe('toHoldingPosition', () => {
  it('reads v2 knobs from rebalance_settings and prefers the stored sector', () => {
    const i = {
      symbol: 'AAA', shares: 5, buy_price: 100, current_price: 110,
      sector: 'Tech', instrument_sub_type: 'Growth',
      rebalance_settings: '{"targetWeight":0.4,"conviction":true,"mom6m":0.12}',
    } as InvRow;
    expect(toHoldingPosition(i)).toEqual({
      instrument: 'AAA', quantity: 5, avgCost: 100, ltp: 110, type: 'Growth',
      sector: 'Tech', targetWeight: 0.4, conviction: true, paused: false,
      trend: null, mom6m: 0.12, dividendYield: 0,
    });
  });

  it('turns the stored dividend yield percent into a fraction', () => {
    const i = {
      symbol: 'BBB', shares: 5, buy_price: 100, current_price: 110,
      sector: null, instrument_sub_type: 'Dividend', dividend_yield: 6.2,
      rebalance_settings: null,
    } as InvRow;
    expect(toHoldingPosition(i).dividendYield).toBeCloseTo(0.062, 10);
  });
});

describe('config and CSV edge cases', () => {
  it('keeps a persisted NULL on update and reports it instead of re-defaulting', () => {
    const base = configCandidate(null, {});
    base.contribution = null;
    const next = configCandidate(base, {});
    expect(next.contribution).toBeNull();
    expect(validateConfig(next)).toContain('Contribution is not a number');
    expect(validateConfig(configCandidate(null, { contribution: 'garbage' })))
      .toContain('Contribution is not a number');
  });

  it('truncates max_orders and lets an explicit null overwrite', () => {
    expect(configCandidate(null, { max_orders: '8.9' }).max_orders).toBe(8);
    expect(configCandidate(null, { contribution: 5000, contribution_again: 1 }).contribution).toBe(5000);
    expect(configCandidate(null, { target_mode: null }).target_mode).toBeNull();
  });

  it('parses quoted CSV headers and embedded commas like Ruby CSV', () => {
    const { rows } = parseInvestmentCsv('SYMBOL,Shares,Buy Price\n"a,b",1,2\n');
    expect(rows).toHaveLength(1);
    expect(rows[0].symbol).toBe('A,B');
    expect(rows[0].buy_price).toBe(2);
  });

  it('rounds equal weights for multiple assets and leaks NaN when all costs are zero', () => {
    const equal = (symbol: string) => ({ symbol, expected_return: 0.1, volatility: 0.2 });
    const r = optimizeAllocation([equal('A'), equal('B'), equal('C')], 0.5);
    expect(r.optimal_weights.map((w) => w.weight)).toEqual([0.3333, 0.3333, 0.3333]);

    // Rails divides by a zero total here; the port preserves the NaN rather
    // than inventing a fallback.
    const zero = optimizeAllocation([
      { symbol: 'A', expected_return: null, volatility: null },
      { symbol: 'B', expected_return: null, volatility: null },
    ], 0.5);
    expect(zero.optimal_weights.map((w) => w.weight)).toEqual([NaN, NaN]);
  });
});

// ---- router / SQL characterization -----------------------------------------

const PORTFOLIOS_SCHEMA = `
CREATE TABLE users (
  id TEXT PRIMARY KEY, email TEXT NOT NULL, first_name TEXT, last_name TEXT,
  avatar_url TEXT, onboarded INTEGER, theme TEXT, currency TEXT, timezone TEXT,
  created_at TEXT NOT NULL
);
CREATE TABLE sessions (
  token TEXT PRIMARY KEY, user_id TEXT NOT NULL, expires_at TEXT NOT NULL, revoked_at TEXT
);
CREATE TABLE sectors (id TEXT PRIMARY KEY, name TEXT NOT NULL);
CREATE TABLE portfolios (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, goal TEXT, risk_tolerance NUMERIC,
  currency_code TEXT NOT NULL DEFAULT 'INR', target_allocation TEXT, current_allocation TEXT,
  created_at TEXT NOT NULL, updated_at TEXT, user_id TEXT NOT NULL
);
CREATE TABLE investments (
  id TEXT PRIMARY KEY, portfolio_id TEXT NOT NULL, symbol TEXT, name TEXT,
  investment_type TEXT, exchange TEXT, shares NUMERIC, buy_price NUMERIC,
  current_price NUMERIC, dividend_yield NUMERIC, sector TEXT, sector_id TEXT,
  currency_code TEXT NOT NULL DEFAULT 'INR', instrument_sub_type TEXT,
  rebalance_settings TEXT, created_at TEXT, updated_at TEXT
);
CREATE TABLE dividend_sips (
  id TEXT PRIMARY KEY, portfolio_id TEXT NOT NULL, amount NUMERIC NOT NULL,
  frequency TEXT, status TEXT, target_income NUMERIC, next_execution TEXT
);
CREATE TABLE rebalance_configs (
  id TEXT PRIMARY KEY, portfolio_id TEXT NOT NULL,
  contribution NUMERIC, dividend_ratio NUMERIC, growth_ratio NUMERIC, dip_threshold NUMERIC,
  dip_boost NUMERIC, trend_down_penalty NUMERIC, momentum_tilt NUMERIC,
  max_position_weight NUMERIC, max_sector_weight NUMERIC, max_add_share NUMERIC,
  fee_reserve_pct NUMERIC, min_order_value NUMERIC, max_orders INTEGER,
  target_mode TEXT, monthly_fixed_expenses NUMERIC, allocation_method TEXT,
  created_at TEXT, updated_at TEXT
);
`;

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

const TOK1 = 'wave3-tok-u1';
const TOK2 = 'wave3-tok-u2';
let db: D1Database;

beforeEach(async () => {
  db = new D1Database(new DatabaseSync(':memory:'));
  db.exec(PORTFOLIOS_SCHEMA);
  const future = new Date(Date.now() + 600_000).toISOString();

  db.prepare('INSERT INTO users (id, email, first_name, last_name, avatar_url, onboarded, theme, currency, timezone, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)')
    .bind('u1', 'a@b.c', 'A', 'B', null, 1, null, 'INR', 'IST', '2026-01-01').run();
  db.prepare('INSERT INTO users (id, email, first_name, last_name, avatar_url, onboarded, theme, currency, timezone, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)')
    .bind('u2', 'c@d.e', 'C', 'D', null, 1, null, 'USD', 'UTC', '2026-01-01').run();
  const addSession = db.prepare('INSERT INTO sessions (token, user_id, expires_at, revoked_at) VALUES (?, ?, ?, ?)');
  addSession.bind(await sha256Hex(TOK1), 'u1', future, null).run();
  addSession.bind(await sha256Hex(TOK2), 'u2', future, null).run();

  db.prepare('INSERT INTO sectors (id, name) VALUES (?, ?)').bind('s1', 'Tech').run();
  const addPortfolio = db.prepare('INSERT INTO portfolios (id, name, goal, risk_tolerance, currency_code, target_allocation, current_allocation, created_at, user_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)');
  addPortfolio.bind('p1', 'Core', 'growth', 0.5, 'INR', '{"stock":0.6}', '{}', '2026-01-01', 'u1').run();
  addPortfolio.bind('p2', 'Bob', 'income', 0.3, 'USD', null, '{}', '2026-01-01', 'u2').run();
  addPortfolio.bind('p3', 'Empty', 'balanced', 0.5, 'INR', null, '{}', '2026-01-01', 'u1').run();

  const addInvestment = db.prepare(
    `INSERT INTO investments (id, portfolio_id, symbol, name, investment_type, exchange, shares,
       buy_price, current_price, dividend_yield, sector, sector_id, currency_code,
       instrument_sub_type, rebalance_settings, created_at, updated_at)
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
  );
  addInvestment.bind('i1', 'p1', 'RELIANCE', 'Reliance', 'stock', 'NSE', 10, 1000, 1200, 2, 'Tech', 's1', 'INR', 'Growth', '{"targetWeight":0.6,"conviction":true}', '2026-01-01', '2026-01-01').run();
  addInvestment.bind('i2', 'p1', 'BANK', 'Bank ETF', 'etf', 'NSE', 0, 100, 100, null, null, null, 'INR', 'Growth', null, '2026-01-02', '2026-01-02').run();
  addInvestment.bind('i3', 'p2', 'BOB', 'Bobco', 'stock', 'NSE', 5, 10, 11, null, null, null, 'USD', 'Growth', null, '2026-01-01', '2026-01-01').run();

  db.prepare('INSERT INTO dividend_sips (id, portfolio_id, amount, frequency, status, target_income, next_execution) VALUES (?, ?, ?, ?, ?, ?, ?)')
    .bind('ds1', 'p1', 1000, 'monthly', 'active', 500, '2026-02-01').run();

  const c = configCandidate(null, {});
  db.prepare(
    `INSERT INTO rebalance_configs (id, portfolio_id, contribution, dividend_ratio, growth_ratio,
       dip_threshold, dip_boost, trend_down_penalty, momentum_tilt, max_position_weight,
       max_sector_weight, max_add_share, fee_reserve_pct, min_order_value, max_orders,
       target_mode, monthly_fixed_expenses, allocation_method, created_at, updated_at)
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
  ).bind('rc1', 'p1', c.contribution, c.dividend_ratio, c.growth_ratio, c.dip_threshold,
    c.dip_boost, c.trend_down_penalty, c.momentum_tilt, c.max_position_weight,
    c.max_sector_weight, c.max_add_share, c.fee_reserve_pct, c.min_order_value, c.max_orders,
    c.target_mode, c.monthly_fixed_expenses, c.allocation_method, '2026-01-01', '2026-01-01').run();
});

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

describe('GET / and GET /:id (nested serialization)', () => {
  it('renders portfolioJson with totals, sector allocation, sips, nested investments and config', async () => {
    const res = await request('/');
    expect(res.status).toBe(200);
    const body = await res.json() as Array<Record<string, any>>;
    // Seeded created_at is equal for all rows; assert scope, not rowid order.
    expect(body.map((p) => p.id).sort()).toEqual(['p1', 'p3']);
    const p1 = body.find((p) => p.id === 'p1')!;
    expect(p1.total_value).toBe(12000);
    expect(p1.allocation_summary).toEqual({ sectors: { Tech: 12000, '': 0 }, dividend_sips: 1000 });
    expect(p1.dividend_sips).toEqual([{
      id: 'ds1', amount: 1000, frequency: 'monthly', status: 'active',
      target_income: 500, next_execution: '2026-02-01',
    }]);
    expect(p1.investments[0]).toEqual({
      id: 'i1', symbol: 'RELIANCE', name: 'Reliance', investment_type: 'stock', exchange: 'NSE',
      shares: 10, buy_price: 1000, current_price: 1200, current_value: 12000,
      cost_basis: 10000, gain_loss: 2000, gain_loss_pct: 20, dividend_yield: 2,
      sector: 'Tech', sector_id: 's1', currency_code: 'INR', instrument_sub_type: 'Growth',
      rebalance_settings: { targetWeight: 0.6, conviction: true },
    });
    expect(p1.rebalance_config).toEqual({
      contribution: 21000, dividendRatio: 0.6, growthRatio: 0.4, dipThreshold: -0.1,
      dipBoost: 1.25, trendDownPenalty: 0.5, momentumTilt: 0.25,
      maxPositionWeight: 0.1, maxSectorWeight: 0.25, maxAddShare: 0.3,
      feeReservePct: 0.003, minOrderValue: 500, maxOrders: 8, targetMode: 'equal',
      monthlyFixedExpenses: 0, allocationMethod: 'FIXED_SPLIT',
    });
    const empty = body.find((p) => p.id === 'p3')!;
    expect(empty.total_value).toBe(0);
    expect(empty.rebalance_config).toBeNull();
  });

  it('shows a portfolio to its owner and 404s to another user', async () => {
    const res = await request('/p1');
    expect(res.status).toBe(200);
    expect((await res.json() as { id: string }).id).toBe('p1');

    const foreign = await request('/p2');
    expect(foreign.status).toBe(404);
    expect(await foreign.json()).toEqual({ success: false, message: 'Record not found' });
  });
});

describe('POST / and PUT /:id', () => {
  const valid = { name: 'New', goal: 'growth', risk_tolerance: 0.7, currency_code: 'INR' };

  it('creates a portfolio with defaults and returns the nested view', async () => {
    const res = await jsonRequest('/', 'POST', valid);
    expect(res.status).toBe(201);
    const body = await res.json() as Record<string, unknown>;
    expect(body).toMatchObject({ name: 'New', goal: 'growth', risk_tolerance: 0.7, total_value: 0 });
    expect(body.rebalance_config).toBeNull();
    const stored = await db.prepare('SELECT currency_code, current_allocation FROM portfolios WHERE id = ?').bind(body.id).first();
    expect(stored).toEqual({ currency_code: 'INR', current_allocation: '{}' });
  });

  it('accepts the nested portfolio envelope', async () => {
    const res = await jsonRequest('/', 'POST', { portfolio: valid });
    expect(res.status).toBe(201);
    expect((await res.json() as { name: string }).name).toBe('New');
  });

  it('reports validation errors in model order', async () => {
    const res = await jsonRequest('/', 'POST', {
      name: '', risk_tolerance: 1.5, goal: 'nope', currency_code: 'XYZ',
    });
    expect(res.status).toBe(422);
    expect(await res.json()).toEqual({
      success: false, message: 'Validation failed', errors: [
        "Name can't be blank",
        'Risk tolerance must be less than or equal to 1',
        'Goal is not included in the list',
        'Currency code is not included in the list',
      ],
    });
  });

  it('updates only supplied fields and serializes the fresh row', async () => {
    const res = await jsonRequest('/p1', 'PUT', { name: 'Renamed', risk_tolerance: 0.9 });
    expect(res.status).toBe(200);
    const body = await res.json() as Record<string, unknown>;
    expect(body).toMatchObject({ name: 'Renamed', risk_tolerance: 0.9, goal: 'growth', total_value: 12000 });
  });

  it('does not update a foreign portfolio', async () => {
    const res = await jsonRequest('/p2', 'PUT', { name: 'Hijack' });
    expect(res.status).toBe(404);
    const stored = await db.prepare('SELECT name FROM portfolios WHERE id = ?').bind('p2').first();
    expect(stored).toEqual({ name: 'Bob' });
  });
});

describe('rebalance endpoints', () => {
  it('v1 rebalances only stock/ETF rows with Rails falsy-yield defaults', async () => {
    const res = await jsonRequest('/p1/rebalance', 'POST', {});
    expect(res.status).toBe(200);
    const body = await res.json() as Record<string, any>;
    expect(body.optimal_weights).toEqual([
      { asset: 'RELIANCE', weight: 0.4231 }, { asset: 'BANK', weight: 0.5769 },
    ]);
    expect(body.volatility).toBe(0.1431);
    expect(body.expected_return).toBeCloseTo(0.066152, 6);
    expect(body.sharpe_ratio).toBe(0.11);
  });

  it('v1 answers with a message when there are no stocks or ETFs', async () => {
    const res = await jsonRequest('/p3/rebalance', 'POST', {});
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ message: 'No stock or ETF investments to rebalance' });
  });

  it('v2 persists config and prices only holdings with shares and current_price', async () => {
    const res = await jsonRequest('/p1/rebalance_v2', 'POST', {
      rebalance_config: { contribution: 30000, max_orders: '4.7' },
    });
    expect(res.status).toBe(200);
    const body = await res.json() as Record<string, any>;
    expect(body.config).toMatchObject({ contribution: 30000, maxOrders: 4, dividendRatio: 0.6 });
    expect(body.holdings).toEqual([{
      instrument: 'RELIANCE', quantity: 10, avgCost: 1000, ltp: 1200, type: 'Growth',
      sector: 'Tech', targetWeight: 0.6, conviction: true, paused: false,
      trend: null, mom6m: null, dividendYield: 0.02,
    }]);
    expect(body.warnings).toEqual([]);
  });

  it('v2 rejects an invalid config patch before saving', async () => {
    const res = await jsonRequest('/p1/rebalance_v2', 'POST', {
      rebalance_config: { allocation_method: 'NOPE' },
    });
    expect(res.status).toBe(422);
    expect(await res.json()).toEqual({
      success: false, message: 'Validation failed',
      errors: ['Allocation method is not included in the list'],
    });
  });

  it('v2 warns when no priced holdings exist', async () => {
    const res = await jsonRequest('/p3/rebalance_v2', 'POST', {});
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ rows: [], summary: {}, warnings: ['No priced holdings found'] });
  });

  it('GET config returns engine keys; PUT config requires the envelope and persists', async () => {
    const get = await jsonRequest('/p3/rebalance_config', 'POST', {}); // wrong method → 404, route is GET
    expect(get.status).toBe(404);
    const read = await request('/p3/rebalance_config');
    expect(await read.json()).toMatchObject({ contribution: 21000, allocationMethod: 'FIXED_SPLIT' });

    const missing = await jsonRequest('/p3/rebalance_config', 'PUT', {});
    expect(missing.status).toBe(400);
    expect(await missing.json()).toEqual({
      success: false, message: 'param is missing or the value is empty: rebalance_config',
    });

    const saved = await jsonRequest('/p3/rebalance_config', 'PUT', {
      rebalance_config: { contribution: 42000, allocation_method: 'TARGET_DRIFT' },
    });
    expect(saved.status).toBe(200);
    expect(await saved.json()).toMatchObject({ contribution: 42000, allocationMethod: 'TARGET_DRIFT' });
  });
});

describe('import_investments and DELETE /:id', () => {
  const csv = 'symbol,shares,buy_price,name,investment_type,target_weight,conviction\n'
    + 'reliance,10,1200,Reliance,STOCK,0.3,true\n'
    + ',5,100\n';

  function formRequest(path: string, token: string | null = TOK1) {
    const form = new FormData();
    form.append('file', new File([csv], 'holdings.csv', { type: 'text/csv' }));
    return request(path, token, { method: 'POST', body: form });
  }

  it('previews without writing', async () => {
    const res = await formRequest('/p3/import_investments?preview=true');
    expect(res.status).toBe(200);
    const body = await res.json() as Record<string, any>;
    expect(body.preview).toHaveLength(1);
    expect(body.preview[0]).toMatchObject({ symbol: 'RELIANCE', shares: 10, buy_price: 1200 });
    expect(body.warnings[0].errors).toEqual(['Symbol required']);
    expect(await db.prepare('SELECT id FROM investments WHERE portfolio_id = ?').bind('p3').all()).toEqual({ results: [] });
  });

  it('imports valid rows and reports warnings', async () => {
    const res = await formRequest('/p3/import_investments');
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ created: 1, errors: [{
      row: { symbol: '', shares: '5', buy_price: '100', name: null, investment_type: null, target_weight: null, conviction: null },
      errors: ['Symbol required'],
    }] });
    const stored = await db.prepare('SELECT symbol, sector_id, rebalance_settings FROM investments WHERE portfolio_id = ?').bind('p3').all();
    expect(stored.results).toEqual([{
      symbol: 'RELIANCE', sector_id: null, // no sector column in the CSV
      rebalance_settings: '{"conviction":true,"paused":false,"targetWeight":0.3}',
    }]);
  });

  it('requires a file', async () => {
    const res = await request('/p3/import_investments', TOK1, { method: 'POST' });
    expect(res.status).toBe(422);
    expect(await res.json()).toEqual({ success: false, message: 'No file provided' });
  });

  it('deletes only the owner\'s portfolio with a 204', async () => {
    const ok = await request('/p1', TOK1, { method: 'DELETE' });
    expect(ok.status).toBe(204);
    expect(await db.prepare('SELECT id FROM portfolios WHERE id = ?').bind('p1').first()).toBeNull();

    const foreign = await request('/p2', TOK1, { method: 'DELETE' });
    expect(foreign.status).toBe(404);
    expect(await db.prepare('SELECT id FROM portfolios WHERE id = ?').bind('p2').first()).not.toBeNull();
  });
});
