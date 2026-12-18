// task 316/task 320 — natural-language search over the caller's own transactions.
// Mounted at /api/v1/transactions/search (and the short /api/transactions/search
// alias). The transaction router's `/:id` would swallow `/search`, so this is
// mounted as its own prefix rather than added to that router.

import { Hono } from 'hono';
import type { AppEnv } from '../index';
import { originGuard, rateLimit, requireAuth } from '../auth';
import { embedTexts } from '../embed-client';
import { error } from './util';
import { loadVectors, rank, storeVectors, type StoredVector } from './vectors';

export const search = new Hono<AppEnv>();
search.use('*', originGuard, requireAuth, rateLimit);

search.get('/', async (c) => {
  const q = (c.req.query('q') ?? '').trim();
  if (q.length === 0 || q.length > 200) return error(c, 'q must be 1-200 characters', 400);
  const limit = Math.min(100, Math.max(1, Number.parseInt(c.req.query('limit') || '20', 10) || 20));

  const { vectors, source, model } = await embedTexts(c.env, [q]);
  // The user id is bound into the read — another household's vectors cannot
  // reach the ranking even if their transaction ids are known.
  const stored = await loadVectors(c.env.DB, c.get('user').id);
  const results = rank(vectors[0], stored, limit);
  return c.json({ results, count: results.length, source, model });
});

// One-shot backfill, token-gated (not session-gated): call it from a shell with
// `curl -X POST -H 'X-Backfill-Token: ...' /api/v1/transactions/embeddings/backfill`.
export const backfill = new Hono<AppEnv>();
backfill.use('*', originGuard);

type BackfillRow = {
  id: string; user_id: string; description: string;
  merchant: string | null; category_name: string | null;
};

backfill.post('/', async (c) => {
  const token = c.req.header('X-Backfill-Token');
  const secret = c.env.EMBED_BACKFILL_TOKEN;
  if (!secret || !token || token !== secret) return c.json({ error: 'unauthorized' }, 401);

  const body = await c.req.json().catch(() => ({})) as { user_id?: unknown; limit?: unknown };
  const userId = typeof body.user_id === 'string' ? body.user_id : null;
  const limit = Math.min(1000, Math.max(1, Number(body.limit) || 100));

  const rows = await c.env.DB.prepare(
    `SELECT t.id, t.user_id, t.description, t.merchant, bc.name AS category_name
       FROM transactions t
       LEFT JOIN budget_categories bc ON bc.id = t.budget_category_id AND bc.user_id = t.user_id
       LEFT JOIN transaction_embeddings e ON e.transaction_id = t.id
      WHERE e.transaction_id IS NULL ${userId ? 'AND t.user_id = ?' : ''}
      ORDER BY t.created_at DESC LIMIT ?`,
  ).bind(...(userId ? [userId] : []), limit).all<BackfillRow>();

  if (rows.results.length === 0) return c.json({ indexed: 0, users: 0 });
  const texts = rows.results.map(
    (r) => [r.description, r.merchant ?? '', r.category_name ?? ''].filter(Boolean).join(' ').slice(0, 2000),
  );
  const { vectors } = await embedTexts(c.env, texts);
  const byUser = new Map<string, StoredVector[]>();
  rows.results.forEach((r, i) => {
    const list = byUser.get(r.user_id) ?? [];
    list.push({ id: r.id, vector: vectors[i] });
    byUser.set(r.user_id, list);
  });
  for (const [uid, entries] of byUser) await storeVectors(c.env.DB, uid, entries);
  return c.json({ indexed: rows.results.length, users: byUser.size });
});
