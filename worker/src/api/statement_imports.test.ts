// Statement imports router characterization tests — wave 7 of task 346.

import { beforeEach, describe, expect, it } from 'vitest';
import router from './statement_imports';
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
CREATE TABLE statement_imports (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, status TEXT NOT NULL, bank TEXT,
  file_digest TEXT NOT NULL, file_size NUMERIC NOT NULL, result TEXT, error TEXT,
  confirmed_at TEXT, confirmed_count INTEGER, created_at TEXT NOT NULL, updated_at TEXT
);
CREATE TABLE job_queue (
  id TEXT PRIMARY KEY, type TEXT NOT NULL, payload TEXT NOT NULL, run_at TEXT NOT NULL,
  max_attempts INTEGER NOT NULL, attempts INTEGER DEFAULT 0, created_at TEXT NOT NULL
);
CREATE TABLE transactions (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, description TEXT NOT NULL, amount NUMERIC NOT NULL,
  transaction_type TEXT NOT NULL, transaction_date TEXT NOT NULL, currency_code TEXT,
  merchant TEXT, notes TEXT, created_at TEXT NOT NULL, updated_at TEXT
);
`;

const TOK1 = 'wave7-import-tok-u1';
const TOK2 = 'wave7-import-tok-u2';
const DIGEST = 'a'.repeat(64);
let db: D1Database;

const rows = async (sql: string, ...params: unknown[]) => {
  const r = await db.prepare(sql).bind(...params).all();
  return r.results as Array<Record<string, unknown>>;
};

beforeEach(async () => {
  db = openD1(SCHEMA);
  const addUser = db.prepare('INSERT INTO users (id, email, first_name, last_name, avatar_url, onboarded, theme, currency, timezone, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)');
  addUser.bind('u1', 'a@b.c', 'A', 'B', null, 1, null, 'INR', 'IST', '2026-01-01').run();
  addUser.bind('u2', 'c@d.e', 'C', 'D', null, 1, null, 'USD', 'UTC', '2026-01-01').run();
  await seedSession(db, TOK1, 'u1');
  await seedSession(db, TOK2, 'u2');
});

function request(path: string, token: string | null = TOK1, init: RequestInit = {}) {
  const headers: Record<string, string> = { ...(init.headers as Record<string, string> | undefined) };
  if (token) headers.Cookie = `sampada_session=${token}`;
  return router.request(path, { ...init, headers }, {
    DB: db, ALLOWED_ORIGINS: 'http://localhost:5173',
  } as never);
}

function post(path: string, body: unknown, token: string | null = TOK1) {
  return request(path, token, {
    method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
  });
}

const transactions = [
  { transaction_date: '2026-06-01', description: 'Coffee', amount: 50, transaction_type: 'expense', category: 'Food', merchant: 'Cafe' },
  { transaction_date: '2026-06-02', description: 'Salary', amount: 1000, transaction_type: 'income' },
];
const validBody = { bank: 'HDFC', file_digest: DIGEST, file_size: 1024, transactions, trust: false };

describe('POST / validation', () => {
  it('rejects a bad digest, bad size and empty/invalid rows', async () => {
    expect((await post('/', { ...validBody, file_digest: 'nope' })).status).toBe(400);
    expect(((await (await post('/', { ...validBody, file_digest: 'nope' })).json()) as Record<string, unknown>).message).toBe('invalid file digest');
    expect((await post('/', { ...validBody, file_size: 11 * 1024 * 1024 })).status).toBe(400);
    expect((await post('/', { ...validBody, transactions: [] })).status).toBe(400);
    expect((await post('/', { ...validBody, transactions: [{ transaction_date: 'bad', amount: 0, description: '' }] })).status).toBe(400);
  });

  it('queues a valid import and de-dupes the same digest for the same user', async () => {
    const res = await post('/', validBody);
    expect(res.status).toBe(200);
    const b = await res.json() as { id: string; status: string };
    expect(b.status).toBe('queued');
    expect((await rows('SELECT type, payload FROM job_queue'))[0]).toMatchObject({
      type: 'import_statement', payload: JSON.stringify({ import_id: b.id }),
    });
    const again = await (await post('/', validBody)).json() as Record<string, unknown>;
    expect(again).toMatchObject({ id: b.id, status: 'queued' });
    expect(await rows('SELECT id FROM statement_imports')).toHaveLength(1);
  });
});

describe('GET /:id and confirm', () => {
  async function seedDone(status = 'done') {
    const res = await (await post('/', validBody)).json() as { id: string };
    await db.prepare('UPDATE statement_imports SET status = ? WHERE id = ?').bind(status, res.id).run();
    return res.id;
  }

  it('serves the parsed result only to the owner', async () => {
    const id = await seedDone();
    const b = await (await request(`/${id}`)).json() as Record<string, any>;
    expect(b).toMatchObject({ id, status: 'done', confirmed_count: 0 });
    expect(b.result.transactions).toHaveLength(2);
    expect((await request(`/${id}`, TOK2)).status).toBe(404);
  });

  it('refuses to confirm an import that is not done', async () => {
    const id = await seedDone('queued');
    const res = await post(`/${id}/confirm`, { selected: [0] });
    expect(res.status).toBe(409);
    expect(await res.json()).toEqual({ success: false, message: 'Import is not ready' });
  });

  it('imports only valid selected rows and records the count', async () => {
    const id = await seedDone();
    const res = await post(`/${id}/confirm`, { selected: [0, 1, 99] });
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ imported: 2 });
    const b = await (await request(`/${id}`)).json() as Record<string, unknown>;
    expect((b as Record<string, unknown>).confirmed_count).toBe(2);
    const inserted = await rows('SELECT description, amount, transaction_type, merchant, notes FROM transactions ORDER BY rowid');
    expect(inserted).toEqual([
      { description: 'Coffee', amount: 50, transaction_type: 'expense', merchant: 'Cafe', notes: 'Food' },
      { description: 'Salary', amount: 1000, transaction_type: 'income', merchant: null, notes: null },
    ]);
  });
});
