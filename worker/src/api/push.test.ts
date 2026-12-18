// Web Push subscription router characterization tests — wave 5 of task 346.

import { beforeEach, describe, expect, it } from 'vitest';
import router from './push';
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
CREATE TABLE push_subscriptions (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, endpoint TEXT NOT NULL,
  p256dh TEXT NOT NULL, auth TEXT NOT NULL, user_agent TEXT, expires_at TEXT, created_at TEXT NOT NULL
);
`;

const TOK1 = 'wave5-push-tok-u1';
const TOK2 = 'wave5-push-tok-u2';
let db: D1Database;

beforeEach(async () => {
  db = openD1(SCHEMA);
  const addUser = db.prepare('INSERT INTO users (id, email, first_name, last_name, avatar_url, onboarded, theme, currency, timezone, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)');
  addUser.bind('u1', 'a@b.c', 'A', 'B', null, 1, null, 'INR', 'IST', '2026-01-01').run();
  addUser.bind('u2', 'c@d.e', 'C', 'D', null, 1, null, 'USD', 'UTC', '2026-01-01').run();
  await seedSession(db, TOK1, 'u1');
  await seedSession(db, TOK2, 'u2');
  await db.prepare('INSERT INTO push_subscriptions (id, user_id, endpoint, p256dh, auth, user_agent, expires_at, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)')
    .bind('ps1', 'u1', 'https://push.example/1', 'p1', 'a1', 'Mozilla', null, '2026-01-01').run();
  await db.prepare('INSERT INTO push_subscriptions (id, user_id, endpoint, p256dh, auth, user_agent, expires_at, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)')
    .bind('ps2', 'u2', 'https://push.example/2', 'p2', 'a2', null, null, '2026-01-01').run();
});

function request(path: string, token: string | null = TOK1, init: RequestInit = {}) {
  const headers: Record<string, string> = { ...(init.headers as Record<string, string> | undefined) };
  if (token) headers.Cookie = `sampada_session=${token}`;
  return router.request(path, { ...init, headers }, {
    DB: db, ALLOWED_ORIGINS: 'http://localhost:5173', VAPID_PUBLIC_KEY: 'BElpUbK',
  } as never);
}

function post(body: unknown, token: string | null = TOK1, headers: Record<string, string> = {}) {
  return request('/', token, {
    method: 'POST', headers: { 'Content-Type': 'application/json', ...headers }, body: JSON.stringify(body),
  });
}

describe('GET /', () => {
  it('lists only id + endpoint for the session user', async () => {
    const res = await request('/');
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ data: [{ id: 'ps1', endpoint: 'https://push.example/1' }] });
  });

  it('requires a session', async () => {
    expect((await request('/', null)).status).toBe(401);
  });
});

describe('POST /', () => {
  it('reports all missing fields joined in Rails order', async () => {
    const res = await post({});
    expect(res.status).toBe(422);
    expect(await res.json()).toEqual({
      success: false,
      message: "Endpoint can't be blank, P256dh can't be blank, Auth can't be blank",
    });
  });

  it('creates a subscription with second-precision expiry and the User-Agent', async () => {
    const res = await post({
      endpoint: 'https://push.example/new',
      keys: { p256dh: 'p', auth: 'a' },
      expirationTime: Date.UTC(2027, 0, 1) + 123,
    }, TOK1, { 'User-Agent': 'Sampada/1.0' });
    expect(res.status).toBe(200);
    const body = await res.json() as { id: string; message: string };
    expect(body.message).toBe('Push subscription registered');
    const row = await db.prepare('SELECT user_agent, expires_at FROM push_subscriptions WHERE id = ?').bind(body.id).first();
    // Web Push expirationTime is milliseconds, truncated to whole seconds.
    expect(row).toEqual({ user_agent: 'Sampada/1.0', expires_at: '2027-01-01T00:00:00.000Z' });
  });

  it('upserts an existing endpoint instead of inserting a second row', async () => {
    const res = await post({ endpoint: 'https://push.example/1', keys: { p256dh: 'new', auth: 'new' } });
    expect(res.status).toBe(200);
    expect(await res.json()).toMatchObject({ id: 'ps1', message: 'Push subscription registered' });
    const rows = await db.prepare('SELECT id FROM push_subscriptions WHERE user_id = ?').bind('u1').all();
    expect(rows.results).toEqual([{ id: 'ps1' }]);
    expect((await db.prepare('SELECT p256dh FROM push_subscriptions WHERE id = ?').bind('ps1').first<{ p256dh: string }>())!.p256dh).toBe('new');
  });

  it('rejects an endpoint owned by another user', async () => {
    const res = await post({ endpoint: 'https://push.example/2', keys: { p256dh: 'p', auth: 'a' } });
    expect(res.status).toBe(422);
    expect(await res.json()).toEqual({
      success: false, message: 'Endpoint has already been taken',
    });
  });
});

describe('DELETE /:id and VAPID key', () => {
  it('deletes only the owner\'s subscription', async () => {
    const ok = await request('/ps1', TOK1, { method: 'DELETE' });
    expect(ok.status).toBe(200);
    expect(await ok.json()).toEqual({ message: 'Push subscription removed' });
    expect(await db.prepare('SELECT id FROM push_subscriptions WHERE id = ?').bind('ps1').first()).toBeNull();
    expect((await request('/ps2', TOK1, { method: 'DELETE' })).status).toBe(404);
  });

  it('serves the public VAPID key from the environment', async () => {
    expect(await (await request('/vapid_public_key')).json()).toEqual({ public_key: 'BElpUbK' });
  });
});
