// Insurance policies router characterization tests — wave 7 of task 346.

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import router, { policyJson, type PolicyRow } from './insurance_policies';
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
CREATE TABLE insurance_policies (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, policy_type TEXT, provider_name TEXT,
  premium_amount NUMERIC, premium_frequency TEXT, coverage_amount NUMERIC,
  renewal_date TEXT, notes TEXT, created_at TEXT NOT NULL, updated_at TEXT
);
`;

const TOK1 = 'wave7-policy-tok-u1';
const TOK2 = 'wave7-policy-tok-u2';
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

  const add = db.prepare('INSERT INTO insurance_policies (id, user_id, policy_type, provider_name, premium_amount, premium_frequency, coverage_amount, renewal_date, notes, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)');
  add.bind('p1', 'u1', 'health', 'HDFC', 500, 'monthly', 500000, '2027-01-01', 'family', '2026-01-02').run();
  add.bind('p2', 'u1', 'term_life', 'LIC', 1000, 'yearly', 1000000, '2026-01-01', null, '2026-01-01').run(); // expired
  add.bind('p3', 'u1', 'vehicle', 'ICICI', 300, 'quarterly', 800000, null, null, '2026-01-03').run();
  add.bind('p4', 'u2', 'health', 'Foreign', 10, 'monthly', 100, '2027-01-01', null, '2026-01-01').run();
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

describe('policyJson / reads', () => {
  it('coerces nullable money fields', async () => {
    const row = await db.prepare('SELECT * FROM insurance_policies WHERE id = ?').bind('p3').first<PolicyRow>();
    expect(policyJson(row!)).toEqual({
      id: 'p3', policy_type: 'vehicle', provider_name: 'ICICI', premium_amount: 300,
      premium_frequency: 'quarterly', coverage_amount: 800000, renewal_date: null,
      notes: null, created_at: '2026-01-03',
    });
  });

  it('indexes only unexpired policies, newest-first, for the session user', async () => {
    const b = await (await request('/')).json() as Array<{ id: string }>;
    expect(b.map((p) => p.id)).toEqual(['p3', 'p1']);
    const foreign = await (await request('/', TOK2)).json() as Array<{ id: string }>;
    expect(foreign.map((p) => p.id)).toEqual(['p4']);
  });

  it('shows a policy to its owner and 404s to another user', async () => {
    expect((await (await request('/p1')).json() as { id: string }).id).toBe('p1');
    expect((await request('/p4')).status).toBe(404);
    expect((await request('/', null)).status).toBe(401);
  });
});

describe('writes', () => {
  const valid = {
    policy_type: 'health', provider_name: 'Star', premium_amount: '750',
    premium_frequency: 'monthly', coverage_amount: '500000', renewal_date: '2027-06-01',
  };

  it('creates with numeric casts and accepts the nested envelope', async () => {
    const res = await json('/', 'POST', { insurance_policy: valid });
    expect(res.status).toBe(201);
    expect(await res.json()).toMatchObject({
      policy_type: 'health', provider_name: 'Star', premium_amount: 750, coverage_amount: 500000,
    });
  });

  it('reports every validation error in model order', async () => {
    const res = await json('/', 'POST', {
      policy_type: 'nope', provider_name: '', premium_amount: -1,
      premium_frequency: 'weekly', coverage_amount: 0,
    });
    expect(res.status).toBe(422);
    expect(await res.json()).toEqual({
      success: false, message: 'Validation failed', errors: [
        'Policy type is not included in the list',
        "Provider name can't be blank",
        'Premium amount must be greater than or equal to 0',
        'Premium frequency is not included in the list',
        'Coverage amount must be greater than 0',
      ],
    });
  });

  it('updates only supplied keys and rejects an invalidated merged row', async () => {
    const ok = await json('/p1', 'PUT', { premium_amount: 600, notes: 'updated' });
    expect(ok.status).toBe(200);
    expect(await ok.json()).toMatchObject({ premium_amount: 600, notes: 'updated', provider_name: 'HDFC' });
    const bad = await json('/p1', 'PUT', { policy_type: 'crypto' });
    expect(bad.status).toBe(422);
    expect((await bad.json() as { errors: string[] }).errors)
      .toEqual(['Policy type is not included in the list']);
    expect((await json('/p4', 'PUT', { notes: 'x' })).status).toBe(404);
  });

  it('deletes only the owner\'s policy with 204', async () => {
    expect((await request('/p1', TOK1, { method: 'DELETE' })).status).toBe(204);
    expect(await db.prepare('SELECT id FROM insurance_policies WHERE id = ?').bind('p1').first()).toBeNull();
    expect((await request('/p4', TOK1, { method: 'DELETE' })).status).toBe(404);
  });
});
