// AI settings router characterization tests — wave 5 of task 346.

import { beforeEach, describe, expect, it } from 'vitest';
import router from './ai_settings';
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
`;

const TOK1 = 'wave5-ai-tok-u1';
const TOK2 = 'wave5-ai-tok-u2';
let db: D1Database;

beforeEach(async () => {
  db = openD1(SCHEMA);
  const addUser = db.prepare('INSERT INTO users (id, email, first_name, last_name, avatar_url, onboarded, theme, currency, timezone, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)');
  addUser.bind('u1', 'a@b.c', 'A', 'B', null, 1, null, 'INR', 'IST', '2026-01-01').run();
  addUser.bind('u2', 'c@d.e', 'C', 'D', null, 1, null, 'USD', 'UTC', '2026-01-01').run();
  await seedSession(db, TOK1, 'u1');
  await seedSession(db, TOK2, 'u2');
  await db.prepare('INSERT INTO settings (id, key, value, user_id, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?)')
    .bind('s-foreign', 'ai_api_key', 'sk-u2', 'u2', '2026-01-01', '2026-01-01').run();
});

function request(path: string, token: string | null = TOK1, init: RequestInit = {}) {
  const headers: Record<string, string> = { ...(init.headers as Record<string, string> | undefined) };
  if (token) headers.Cookie = `sampada_session=${token}`;
  return router.request(path, { ...init, headers }, {
    DB: db, ALLOWED_ORIGINS: 'http://localhost:5173',
  } as never);
}

function put(body: unknown, token: string | null = TOK1) {
  return request('/', token, {
    method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
  });
}

const setting = async (key: string, userId = 'u1') =>
  (await db.prepare('SELECT value FROM settings WHERE key = ? AND user_id = ?').bind(key, userId).first<{ value: string }>())?.value;

describe('GET / and GET /:id', () => {
  it('reports an unconfigured default with the four provider presets', async () => {
    for (const path of ['/', '/9']) {
      const res = await request(path);
      expect(res.status).toBe(200);
      const b = await res.json() as Record<string, any>;
      expect(b).toMatchObject({ provider: null, configured: false, key_present: false, model: 'gpt-4o-mini' });
      expect(Object.keys(b.presets)).toEqual(['openai', 'gemini', 'grok', 'openrouter']);
      expect(b.presets.gemini).toEqual({
        uri: 'https://generativelanguage.googleapis.com/v1beta/openai/', model: 'gemini-1.5-flash',
      });
    }
  });

  it('requires a session', async () => {
    expect((await request('/', null)).status).toBe(401);
  });
});

describe('PUT /', () => {
  it('stores the preset uri/model and marks the user configured', async () => {
    const res = await put({ provider: 'GEMINI', api_key: 'sk-test' });
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ provider: 'gemini', configured: true, key_present: true });
    expect(await setting('ai_uri')).toBe('https://generativelanguage.googleapis.com/v1beta/openai/');
    expect(await setting('ai_model')).toBe('gemini-1.5-flash');
    expect((await (await request('/')).json() as { provider: string }).provider).toBe('gemini');
  });

  it('honours explicit uri/model overrides', async () => {
    await put({ provider: 'openrouter', api_key: 'k', uri: 'https://local/v1', model: 'custom' });
    expect(await setting('ai_uri')).toBe('https://local/v1');
    expect(await setting('ai_model')).toBe('custom');
  });

  it('rejects an unsupported provider with the full choices message', async () => {
    const res = await put({ provider: 'nope' });
    expect(res.status).toBe(422);
    expect(await res.json()).toEqual({
      success: false,
      message: 'Unsupported provider — choose: openai, gemini, grok, openrouter',
    });
  });

  it('clears the stored key when api_key is omitted', async () => {
    await put({ provider: 'openai', api_key: 'sk-test' });
    expect(await setting('ai_api_key')).toBe('sk-test');
    const res = await put({ provider: 'openai' });
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ provider: 'openai', configured: false, key_present: false });
    expect(await setting('ai_api_key')).toBeUndefined();
  });
});

describe('DELETE /', () => {
  it('removes only the session user\'s settings', async () => {
    await put({ provider: 'grok', api_key: 'sk-grok' });
    const res = await request('/', TOK1, { method: 'DELETE' });
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ configured: false });
    expect(await setting('ai_provider')).toBeUndefined();
    expect(await setting('ai_api_key')).toBeUndefined();
    expect(await setting('ai_api_key', 'u2')).toBe('sk-u2');
  });
});
