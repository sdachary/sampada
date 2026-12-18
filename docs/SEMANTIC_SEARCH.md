# Semantic transaction search (task 316)

Natural-language search over a household's own transactions (`"coffee last month"`,
`"electricity bills"`) on free tiers only.

## Endpoints

| Route | Auth | What |
|---|---|---|
| `GET /api/v1/transactions/search?q=...&limit=20` | session cookie | ranked `{id, score}` for the session user only; 1–200 char query |
| `GET /api/transactions/search?q=...` | session cookie | alias of the above |
| `POST /api/v1/transactions/embeddings/backfill` | `X-Backfill-Token` | one-shot backfill of rows with no vector; optional `{user_id, limit}` (≤1000) |

Vectors are written on transaction create and CSV import, and deleted with the
transaction. Embedding failures never fail the write (`embed_index_failed` event).

## Zero-cost contract

| Layer | Choice | Why $0 |
|---|---|---|
| Embedding compute | fine-tuned finance model on oradev CPU via Cloudflare Tunnel, `POST /api/embed` (task 270) | oradev already runs; tunnel free tier |
| Fallback | Workers AI `@cf/baai/bge-small-en-v1.5` (384-d, same contract) | inside the 10k neurons/day free allocation |
| Vector storage | D1 BLOB, one 384-Float32 row per transaction | D1 free tier |

The adapter tries the tunnel first with an **800 ms** timeout, validates the
contract (384-d, batch size), and falls back to Workers AI on any failure,
logging `{"event":"embed_fallback","reason":...}`. No paid embedding API, no
paid vector DB, no GPU at query time.

## Storage cutoff

`ponytail:` brute-force cosine over one D1 read is fine while a household has
**≤ ~2k transactions**. Beyond that, add a `[[vectorize]]` binding, upsert on
write and switch `rank()` to `index.query()` with `topK` — the rest of the
interface stays the same. `worker/migrations/0013_transaction_embeddings.sql`
creates the table; apply with `npm run db:migrate:local` / `:remote`.

## Bindings and secrets

`wrangler.toml` adds `[ai] binding = "AI"`. Set via `wrangler secret put`:

- `EMBED_TUNNEL_URL` — full `/api/embed` URL on the tunnel (omit to use Workers AI only)
- `EMBED_CLIENT_ID`, `EMBED_CLIENT_SECRET` — CF Access service token for the tunnel (never call the endpoint unauthenticated)
- `EMBED_BACKFILL_TOKEN` — bearer-style header value for the one-shot backfill route

The tunnel identity must be licensed for narad's `embed` premium feature;
otherwise it returns 402 and the adapter falls back to Workers AI.

Backfill example:

```sh
curl -X POST https://api.example.com/api/v1/transactions/embeddings/backfill \
  -H 'X-Backfill-Token: <secret>' -H 'Content-Type: application/json' \
  -d '{"limit":500}'
```

## Verify

```sh
cd worker
npm run tsc
npx vitest run src/api/search.test.ts   # ranking, tenant isolation, fallback, rate limit
```
