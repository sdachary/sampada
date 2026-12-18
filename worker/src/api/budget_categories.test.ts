// Budget categories router characterization tests — wave 7 of task 346.

import { beforeEach, describe, expect, it } from 'vitest';
import router from './budget_categories';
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
CREATE TABLE budget_categories (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, name TEXT NOT NULL, icon TEXT,
  color TEXT, sort_order INTEGER, active INTEGER
);
`;

const TOK = 'wave7-cat-tok';
let db: D1Database;

beforeEach(async () => {
  db = openD1(SCHEMA);
  const addUser = db.prepare('INSERT INTO users (id, email, first_name, last_name, avatar_url, onboarded, theme, currency, timezone, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)');
  addUser.bind('u1', 'a@b.c', 'A', 'B', null, 1, null, 'INR', 'IST', '2026-01-01').run();
  addUser.bind('u2', 'c@d.e', 'C', 'D', null, 1, null, 'USD', 'UTC', '2026-01-01').run();
  await seedSession(db, TOK, 'u1');
  const add = db.prepare('INSERT INTO budget_categories (id, user_id, name, icon, color, sort_order, active) VALUES (?, ?, ?, ?, ?, ?, ?)');
  add.bind('c1', 'u1', 'Food', 'utensils', '#f00', 2, 1).run();
  add.bind('c2', 'u1', 'Hidden', null, null, 1, 0).run(); // Rails active=false
  add.bind('c3', 'u1', 'Travel', 'plane', '#0f0', 1, 1).run();
  add.bind('c4', 'u2', 'Foreign', null, null, 0, 1).run();
});

describe('GET /', () => {
  it('returns only active categories in sort order with a zero transaction count', async () => {
    const app = router.request('/', {
      headers: { Cookie: `sampada_session=${TOK}` },
    }, { DB: db, ALLOWED_ORIGINS: 'http://localhost:5173' } as never);
    const response = await app;
    expect(response.status).toBe(200);
    expect(await response.json()).toEqual([
      { id: 'c3', name: 'Travel', icon: 'plane', color: '#0f0', sort_order: 1, active: true, transaction_count: 0 },
      { id: 'c1', name: 'Food', icon: 'utensils', color: '#f00', sort_order: 2, active: true, transaction_count: 0 },
    ]);
  });

  it('requires a session', async () => {
    expect((await router.request('/', {}, { DB: db } as never)).status).toBe(401);
  });
});
