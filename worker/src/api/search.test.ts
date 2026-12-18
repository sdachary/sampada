// task 321 — ranking, tenant isolation, zero paid calls, tunnel fallback.
// The D1 fake filters exactly like the real query (`WHERE user_id = ?`), so a
// cross-tenant leak in the route would show up as a result from the wrong user.

import { afterEach, describe, expect, it, vi } from 'vitest';
import { app } from '../index';
import { embedTexts } from '../embed-client';
import { cosine, decodeVector, encodeVector, rank, type StoredVector } from './vectors';

type VRow = { id: string; user_id: string; embedding: ArrayBuffer };

function vec(at: number): number[] {
  const v = Array(384).fill(0);
  v[at] = 1;
  return v;
}

function fakeDb(vectors: VRow[]) {
  const userRow = {
    id: 'u1', email: 'a@b.c', first_name: 'A', last_name: 'B', avatar_url: null,
    onboarded: 1, theme: null, currency: 'INR', timezone: 'IST',
    expires_at: new Date(Date.now() + 600_000).toISOString(), revoked_at: null,
  };
  return {
    prepare(sql: string) {
      return {
        bind(...args: unknown[]) {
          return {
            first: async () => (sql.includes('FROM sessions') ? userRow : null),
            all: async () => sql.includes('transaction_embeddings')
              ? {
                  results: vectors
                    .filter((v) => v.user_id === args[0])
                    .map((v) => ({ transaction_id: v.id, embedding: v.embedding })),
                }
              : { results: [] },
            run: async () => ({ meta: { changes: 1 } }),
          };
        },
      };
    },
  } as unknown as D1Database;
}

const aiEnv = (vectors: number[][]) => ({
  DB: fakeDb([]),
  AI: { run: async () => ({ data: vectors }) },
  ALLOWED_ORIGINS: 'https://sampada.example.com',
});

afterEach(() => vi.unstubAllGlobals());

describe('vector math and storage', () => {
  it('round-trips a 384-d Float32 vector through D1 BLOB bytes', () => {
    const original = vec(7);
    const decoded = decodeVector(encodeVector(original));
    expect(decoded).toEqual(original);
    expect(decodeVector(new ArrayBuffer(8))).toBeNull();
  });

  it('ranks by cosine and drops non-positive scores', () => {
    const stored: StoredVector[] = [
      { id: 'low', vector: vec(2) }, { id: 'high', vector: vec(0) }, { id: 'zero', vector: vec(1) },
    ];
    expect(cosine(vec(0), vec(1))).toBe(0);
    expect(rank(vec(0), stored, 10)).toEqual([{ id: 'high', score: 1 }]);
  });
});

describe('embed-client', () => {
  it('uses the tunnel when it answers with the declared contract', async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: async () => ({ embeddings: [vec(0)], dimension: 384, model: 'finance-embeddings-v1', input_count: 1 }),
    });
    vi.stubGlobal('fetch', fetchMock);
    const aiRun = vi.fn();
    const env = { EMBED_TUNNEL_URL: 'https://embed.example/api/embed', AI: { run: aiRun } };
    const result = await embedTexts(env, ['coffee']);
    expect(result.source).toBe('tunnel');
    expect(result.vectors).toEqual([vec(0)]);
    expect(aiRun).not.toHaveBeenCalled();
    expect(fetchMock.mock.calls[0][0]).toBe('https://embed.example/api/embed');
  });

  it('falls back to Workers AI on tunnel failure and logs the event', async () => {
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new Error('tunnel down')));
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    const aiRun = vi.fn().mockResolvedValue({ data: [vec(0)] });
    const env = { EMBED_TUNNEL_URL: 'https://embed.example/api/embed', AI: { run: aiRun } };
    const result = await embedTexts(env, ['coffee']);
    expect(result.source).toBe('workers-ai');
    expect(aiRun).toHaveBeenCalledWith('@cf/baai/bge-small-en-v1.5', { text: ['coffee'] });
    expect(JSON.parse(warn.mock.calls[0][0] as string)).toMatchObject({ event: 'embed_fallback' });
    warn.mockRestore();
  });

  it('fails closed when neither backend is configured', async () => {
    await expect(embedTexts({}, ['coffee'])).rejects.toThrow(/no embed backend/);
  });
});

describe('GET /api/v1/transactions/search', () => {
  const vectors: VRow[] = [
    { id: 't1', user_id: 'u1', embedding: encodeVector(vec(0)) },
    { id: 't2', user_id: 'u1', embedding: encodeVector(vec(2)) },
    { id: 'other', user_id: 'u2', embedding: encodeVector(vec(0)) },
  ];

  it('returns only the session user ranked ids, with no paid call', async () => {
    const aiRun = vi.fn().mockResolvedValue({ data: [vec(0)] });
    const env = { ...aiEnv([vec(0)]), DB: fakeDb(vectors), AI: { run: aiRun } };
    const res = await app.request(
      '/api/v1/transactions/search?q=coffee',
      { headers: { Cookie: 'sampada_session=tok', 'cf-connecting-ip': '10.0.0.1' } },
      env as never,
    );
    expect(res.status).toBe(200);
    const body = await res.json() as { results: Array<{ id: string; score: number }>; source: string };
    expect(body.results.map((r) => r.id)).toEqual(['t1']);
    expect(body.source).toBe('workers-ai');
    expect(aiRun).toHaveBeenCalledWith('@cf/baai/bge-small-en-v1.5', { text: ['coffee'] });
  });

  it('rejects an empty query and rate limits per isolate', async () => {
    const env = { ...aiEnv([vec(0)]), DB: fakeDb(vectors) };
    const bad = await app.request('/api/v1/transactions/search?q=', {
      headers: { Cookie: 'sampada_session=tok' },
    }, env as never);
    expect(bad.status).toBe(400);

    let last = 200;
    for (let i = 0; i < 11; i++) {
      const res = await app.request('/api/v1/transactions/search?q=coffee', {
        headers: { Cookie: 'sampada_session=tok', 'cf-connecting-ip': '10.0.0.99' },
      }, env as never);
      last = res.status;
    }
    expect(last).toBe(429);
  });

  it('requires a session', async () => {
    const res = await app.request('/api/v1/transactions/search?q=coffee', {}, aiEnv([vec(0)]) as never);
    expect(res.status).toBe(401);
  });
});
