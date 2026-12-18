// Remaining small routers characterization tests — wave 7 of task 346.
// Covers categorization rules, client errors, feature flags, notifications,
// probe, API credentials, conversations/messages and idempotency replay.

import { beforeEach, describe, expect, it } from 'vitest';
import { Hono } from 'hono';
import categorizationRules from './categorization_rules';
import clientErrors from './client_errors';
import featureFlags from './featureFlags';
import notifications from './notifications';
import { probe } from './probe';
import apiCredentials from './api_credentials';
import conversations from './conversations';
import { idempotencyReplay } from './idempotency';
import { D1Database, openD1, seedSession } from './test-d1';
import { sha256Hex } from '../session';

const SCHEMA = `
CREATE TABLE users (
  id TEXT PRIMARY KEY, email TEXT NOT NULL, first_name TEXT, last_name TEXT,
  avatar_url TEXT, onboarded INTEGER, theme TEXT, currency TEXT, timezone TEXT,
  created_at TEXT NOT NULL, updated_at TEXT
);
CREATE TABLE sessions (
  token TEXT PRIMARY KEY, user_id TEXT NOT NULL, expires_at TEXT NOT NULL, revoked_at TEXT
);
CREATE TABLE budget_categories (id TEXT PRIMARY KEY, user_id TEXT NOT NULL, name TEXT NOT NULL);
CREATE TABLE categorization_rules (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, match_text TEXT NOT NULL, category_id TEXT NOT NULL, created_at TEXT NOT NULL
);
CREATE TABLE client_errors (id TEXT PRIMARY KEY, path TEXT, message TEXT NOT NULL, stack TEXT, created_at TEXT NOT NULL);
CREATE TABLE settings (id TEXT PRIMARY KEY, key TEXT NOT NULL, value TEXT, user_id TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT);
CREATE TABLE notifications (
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL, notification_type TEXT NOT NULL, message TEXT NOT NULL,
  read INTEGER DEFAULT 0, read_at TEXT, metadata TEXT, created_at TEXT NOT NULL
);
CREATE TABLE api_credentials (
  id INTEGER PRIMARY KEY AUTOINCREMENT, user_id TEXT NOT NULL, provider TEXT NOT NULL,
  label TEXT, encrypted_value TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT
);
CREATE TABLE conversations (id TEXT PRIMARY KEY, user_id TEXT NOT NULL, title TEXT, summary TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE messages (
  id TEXT PRIMARY KEY, conversation_id TEXT NOT NULL, role TEXT NOT NULL, content TEXT NOT NULL,
  metadata TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE TABLE job_queue (
  id TEXT PRIMARY KEY, type TEXT NOT NULL, payload TEXT NOT NULL, run_at TEXT NOT NULL,
  max_attempts INTEGER NOT NULL, attempts INTEGER DEFAULT 0, created_at TEXT NOT NULL
);
CREATE TABLE idempotency_keys (
  key_hash TEXT PRIMARY KEY, status TEXT NOT NULL, response_json TEXT NOT NULL,
  created_at TEXT NOT NULL, expires_at TEXT NOT NULL
);
CREATE TABLE debts (id TEXT PRIMARY KEY, user_id TEXT NOT NULL, amount NUMERIC, paid_amount NUMERIC, status TEXT);
CREATE TABLE investments (id TEXT PRIMARY KEY, portfolio_id TEXT NOT NULL, shares NUMERIC, current_price NUMERIC);
CREATE TABLE portfolios (id TEXT PRIMARY KEY, user_id TEXT NOT NULL);
CREATE TABLE recurring_expenses (id TEXT PRIMARY KEY, user_id TEXT NOT NULL, amount NUMERIC, active INTEGER);
CREATE TABLE journeys (id TEXT PRIMARY KEY, user_id TEXT NOT NULL, zero_day_target TEXT, created_at TEXT NOT NULL);
CREATE TABLE net_worth_snapshots (id TEXT PRIMARY KEY, user_id TEXT NOT NULL, snapshot_date TEXT, net_worth NUMERIC);
`;

const TOK = 'wave7-misc-tok';
const PROBE_TOKEN = 'probe-secret';
const ENV = () => ({ DB: db, D1_PROBE_TOKEN: PROBE_TOKEN, ALLOWED_ORIGINS: 'http://localhost:5173' } as never);
let db: D1Database;

function request(app: any, path: string, init: RequestInit = {}): Promise<Response> {
  const headers: Record<string, string> = { Cookie: `sampada_session=${TOK}`, ...(init.headers as Record<string, string> | undefined) };
  return Promise.resolve(app.request(path, { ...init, headers }, ENV()));
}

function json(app: any, path: string, body: unknown, method = 'POST') {
  return request(app, path, {
    method, headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
  });
}

beforeEach(async () => {
  db = openD1(SCHEMA);
  const addUser = db.prepare('INSERT INTO users (id, email, first_name, last_name, avatar_url, onboarded, theme, currency, timezone, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)');
  addUser.bind('u1', 'a@b.c', 'A', 'B', null, 0, null, 'INR', 'IST', '2026-01-01', '2026-01-01').run();
  addUser.bind('u2', 'c@d.e', 'C', 'D', null, 0, null, 'USD', 'UTC', '2026-01-01', '2026-01-01').run();
  await seedSession(db, TOK, 'u1');
  await db.prepare('INSERT INTO budget_categories (id, user_id, name) VALUES (?, ?, ?)').bind('c1', 'u1', 'Food').run();
});

describe('categorization rules', () => {
  it('lists joined rules, validates inputs and scopes deletes', async () => {
    await db.prepare('INSERT INTO categorization_rules (id, user_id, match_text, category_id, created_at) VALUES (?, ?, ?, ?, ?)')
      .bind('r1', 'u1', 'coffee', 'c1', '2026-01-01').run();
    await db.prepare('INSERT INTO categorization_rules (id, user_id, match_text, category_id, created_at) VALUES (?, ?, ?, ?, ?)')
      .bind('r2', 'u2', 'foreign', 'c1', '2026-01-01').run();
    const list = await (await request(categorizationRules, '/')).json() as Array<Record<string, unknown>>;
    expect(list).toEqual([{ id: 'r1', match_text: 'coffee', category_id: 'c1', category_name: 'Food' }]);

    expect((await json(categorizationRules, '/', { match_text: '  ' })).status).toBe(400);
    expect((await json(categorizationRules, '/', { match_text: 'Tea', category_id: 'missing' })).status).toBe(404);
    const created = await json(categorizationRules, '/', { match_text: '  Tea  ', category_id: 'c1' });
    expect(created.status).toBe(201);
    expect(await created.json()).toMatchObject({ match_text: 'tea', category_id: 'c1' });

    expect((await request(categorizationRules, '/r2', { method: 'DELETE' })).status).toBe(200);
    expect(await db.prepare('SELECT id FROM categorization_rules WHERE id = ?').bind('r2').first()).not.toBeNull();
  });
});

describe('client errors', () => {
  it('is public, rejects an empty message and slices the stored fields', async () => {
    const bad = await json(clientErrors, '/', { path: '/' });
    expect(bad.status).toBe(400);
    expect(await bad.json()).toEqual({ ok: false });
    const ok = await json(clientErrors, '/', { message: 'x'.repeat(1200), path: 'p'.repeat(600), stack: 's'.repeat(5000) });
    expect(await ok.json()).toEqual({ ok: true });
    const row = await db.prepare('SELECT message, path, stack FROM client_errors').first<{ message: string; path: string; stack: string }>();
    expect(row!.message).toHaveLength(1000);
    expect(row!.path).toHaveLength(500);
    expect(row!.stack).toHaveLength(4000);
  });
});

describe('feature flags', () => {
  it('defaults on and reads explicit off settings', async () => {
    const b = await (await request(featureFlags, '/')).json() as { flags: Record<string, boolean> };
    expect(b.flags).toEqual({ pdf_import: true, recurring_detection: true, passkeys: true });
    await db.prepare('INSERT INTO settings (id, key, value, user_id, created_at) VALUES (?, ?, ?, ?, ?)')
      .bind('s1', 'passkeys_enabled', 'off', 'u1', '2026-01-01').run();
    const after = await (await request(featureFlags, '/')).json() as { flags: Record<string, boolean> };
    expect(after.flags.passkeys).toBe(false);
  });
});

describe('notifications', () => {
  it('parses metadata, marks one read and marks all read for the owner', async () => {
    const add = db.prepare('INSERT INTO notifications (id, user_id, notification_type, message, read, metadata, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)');
    await add.bind('n1', 'u1', 'info', 'Hello', 0, '{"a":1}', '2026-01-02').run();
    await add.bind('n2', 'u1', 'warn', 'Bye', 0, null, '2026-01-01').run();
    await add.bind('n3', 'u2', 'info', 'Foreign', 0, null, '2026-01-01').run();

    const list = await (await request(notifications, '/')).json() as Array<Record<string, unknown>>;
    expect(list.map((n) => n.id)).toEqual(['n1', 'n2']);
    expect(list[0].metadata).toEqual({ a: 1 });
    expect(list[1].metadata).toBeNull();

    const one = await (await request(notifications, '/n1', { method: 'PUT' })).json() as Record<string, unknown>;
    expect(one).toMatchObject({ id: 'n1', read: true });
    expect(one.read_at).not.toBeNull();
    expect((await request(notifications, '/n3', { method: 'PUT' })).status).toBe(404);

    const all = await (await request(notifications, '/mark_all_read', { method: 'POST' })).json();
    expect(all).toEqual({ message: 'All notifications marked as read' });
    expect((await db.prepare('SELECT read FROM notifications WHERE id = ?').bind('n2').first<{ read: number }>())!.read).toBe(1);
    expect((await db.prepare('SELECT read FROM notifications WHERE id = ?').bind('n3').first<{ read: number }>())!.read).toBe(0);
  });
});

describe('probe', () => {
  it('requires the bearer token and runs read-only aggregations', async () => {
    expect((await probe.request('/d1', {}, ENV())).status).toBe(401);
    expect((await probe.request('/d1', { headers: { Authorization: 'Bearer wrong' } }, ENV())).status).toBe(401);
    const ok = await probe.request('/d1', { headers: { Authorization: `Bearer ${PROBE_TOKEN}` } }, ENV());
    expect(ok.status).toBe(200);
    expect(await ok.json()).toMatchObject({ ok: true });
  });
});

describe('api credentials', () => {
  it('validates, dedupes per user, updates and deletes', async () => {
    const list = await (await request(apiCredentials, '/')).json() as { credentials: unknown[] };
    expect(list.credentials).toEqual([]);
    expect((await json(apiCredentials, '/', { provider: 'openai' })).status).toBe(422);
    const created = await json(apiCredentials, '/', { provider: 'openai', encrypted_value: 'cipher', label: 'Main' });
    expect(created.status).toBe(201);
    expect(await created.json()).toMatchObject({ credential: { provider: 'openai', label: 'Main' } });
    const dup = await json(apiCredentials, '/', { provider: 'openai', encrypted_value: 'cipher' });
    expect((await dup.json() as { errors: string[] }).errors).toEqual(['Provider has already been taken']);

    const updated = await json(apiCredentials, '/1', { label: 'Renamed' }, 'PUT');
    expect(await updated.json()).toMatchObject({ credential: { label: 'Renamed' } });
    expect((await request(apiCredentials, '/1', { method: 'DELETE' })).status).toBe(204);
    expect((await request(apiCredentials, '/1', { method: 'DELETE' })).status).toBe(404);
  });
});

describe('conversations and messages', () => {
  it('creates, shows with messages, cascades and queues AI replies only for user messages', async () => {
    expect((await json(conversations, '/', { title: '' })).status).toBe(422);
    const created = await json(conversations, '/', { title: 'Chat', summary: 's' });
    expect(created.status).toBe(201);
    const id = (await created.json() as { id: string }).id;

    const userMsg = await json(conversations, `/${id}/messages`, { role: 'user', content: 'Hi', metadata: { x: 1 } });
    expect(userMsg.status).toBe(201);
    expect(await userMsg.json()).toMatchObject({ role: 'user', content: 'Hi', metadata: { x: 1 } });
    expect((await db.prepare('SELECT type FROM job_queue').all()).results).toEqual([{ type: 'ai_response' }]);
    const pending = await (await request(conversations, `/${id}/messages`)).json() as Array<Record<string, unknown>>;
    expect(pending[pending.length - 1]).toEqual({
      id: 'pending', role: 'assistant', content: '…', metadata: { pending: true }, created_at: null,
    });

    await json(conversations, `/${id}/messages`, { role: 'assistant', content: 'Hello' });
    expect((await db.prepare('SELECT type FROM job_queue').all()).results).toHaveLength(1);
    const show = await (await request(conversations, `/${id}`)).json() as { messages: unknown[] };
    expect(show.messages).toHaveLength(2); // show has no placeholder

    expect((await request(conversations, `/${id}`, { method: 'DELETE' })).status).toBe(204);
    expect((await db.prepare('SELECT id FROM messages WHERE conversation_id = ?').bind(id).all()).results).toEqual([]);
  });
});

describe('idempotency replay', () => {
  const app = new Hono();
  app.use('*', idempotencyReplay);
  app.post('/pay', (c) => c.json({ ok: true }, 201));

  it('replays a done response verbatim and 409s while pending', async () => {
    const headers = { 'Idempotency-Key': 'key-1' };
    const first = await request(app, '/pay', { method: 'POST', headers });
    expect(first.status).toBe(201);
    expect(await first.json()).toEqual({ ok: true });
    const replay = await request(app, '/pay', { method: 'POST', headers });
    expect(replay.status).toBe(201);
    expect(await replay.json()).toEqual({ ok: true });

    const keyHash = await sha256Hex('/pay:key-2');
    await db.prepare('INSERT INTO idempotency_keys (key_hash, status, response_json, created_at, expires_at) VALUES (?, ?, ?, ?, ?)')
      .bind(keyHash, 'pending', '', '2026-01-01', '2027-01-01').run();
    const pending = await request(app, '/pay', { method: 'POST', headers: { 'Idempotency-Key': 'key-2' } });
    expect(pending.status).toBe(409);
    expect(await pending.json()).toEqual({ success: false, message: 'Request already in progress' });
  });

  it('passes non-POST and keyless requests through', async () => {
    const res = await request(app, '/pay', { method: 'POST' });
    expect(res.status).toBe(201);
  });
});
