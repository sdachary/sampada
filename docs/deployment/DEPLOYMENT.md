# Deploying Sampada

Sampada runs entirely on Cloudflare: one native Rust Worker
(`sampada-api-example`) serving `/api/v1/*` plus cron jobs, and a React SPA on
Cloudflare Pages (`sampada.example.com`). The SPA calls `/api/v1/*` same-origin;
there is no Hono worker, Pages proxy, or `WORKER_URL` binding.

Production identifiers:

- Worker: `sampada-api-example` (route `sampada.example.com/api/v1/*`)
- D1 database: `sampada-db-example` (`<D1_DATABASE_ID>`)
- R2 bucket: `sampada-storage`
- Pages project: `sampada` (`https://sampada.example.com`, Git integration on `main`)
- Cloudflare account: account ID from `.secrets/sops/cloudflare.env`

---

## Prerequisites

- Rust `1.100.1` with `wasm32-unknown-unknown` and `wasm-bindgen-cli 0.2.130`.
- `CLOUDFLARE_API_TOKEN` / `CLOUDFLARE_ACCOUNT_ID` from the SOPS Cloudflare env
  (Workers/Pages scopes; the token cannot read D1 — see note below).
- Secrets on `sampada-api-example` (set via `wrangler secret put`, never in git):
  `TURNSTILE_SECRET_KEY`, `RESEND_API_KEY`, `D1_PROBE_TOKEN`.

---

## Deploy the Worker

```bash
sops exec env /path/to/sampada-prod.env \
  'python3 scripts/render-production-config.py'
cd worker/rust/sampada-worker-rs
cargo build --release --lib --target wasm32-unknown-unknown
wasm-bindgen --target bundler --out-dir build \
  target/wasm32-unknown-unknown/release/sampada_worker_rs.wasm
npx wrangler deploy --config wrangler.production.toml
```

`build/shim.mjs` is the entry point and exports both named `fetch` and default
`{ fetch }`. The generated config carries D1 `DB`, R2 `FILES`, `[ai] AI`,
`[vars]`, the `/api/v1/*` route and the two cron triggers (`*/30 * * * *`,
`0 2,3,4,9 * * *`). On the Workers Free plan the account limit is 5 cron
triggers total — clear retired workers' schedules before deploying new ones.

Migrations are forward-only; apply with Wrangler's OAuth profile:

```bash
env -u CLOUDFLARE_API_TOKEN -u CLOUDFLARE_ACCOUNT_ID \
  npx wrangler d1 migrations apply sampada-db-example --remote
```

> The SOPS Cloudflare token is not authorized for D1 (`7403 account not valid`).

---

## Deploy the Frontend

Pages Git integration builds `frontend/` (`npm run build`) on push to `main`.
Keep `VITE_API_URL` unset/empty in Pages env vars so requests go to `/api/v1/*`
same-origin. Security headers are in `frontend/public/_headers`.

---

## Verify

```bash
# Auth route (worker live, no session)
curl -s -w ' [%{http_code}]\n' https://sampada.example.com/api/v1/auth/verify
# => {"valid":false} [401]

# App routes (401 = router mounted; 404/SPA HTML = routing broken)
for p in dashboard sectors feature_flags; do
  curl -s -o /dev/null -w "$p %{http_code}\n" https://sampada.example.com/api/v1/$p
done

# Cookie is read at all (bogus token gives "Session not found", not "No session cookie")
curl -s -H 'Cookie: sampada_session=bogus' https://sampada.example.com/api/v1/auth/me

# D1 probe (requires D1_PROBE_TOKEN)
curl -s -H 'Authorization: Bearer <token>' https://sampada.example.com/api/v1/probe/d1

# Frontend + headers
curl -s -o /dev/null -w '%{http_code}\n' https://sampada.example.com/login
curl -sI https://sampada.example.com/ | grep -i content-security-policy
```

Do not create test users in production; exercise full auth flows locally
(`cd worker/rust/sampada-worker-rs && npx wrangler dev` on `:8788`, with
`frontend/vite.config.js` proxying `/api/v1`), then run `./scripts/clean-local.sh`.

---

## Rollback

- **Frontend:** Cloudflare Pages → previous build.
- **Worker:** `npx wrangler deployments list` then `npx wrangler rollback` in
  `worker/rust/sampada-worker-rs/`.
- **Database:** D1 migrations are forward-only; hotfix via a new migration.
- **Data:** R2 `sampada-storage` objects and D1 exports are retained as rollback data.

## Production Checklist

- [ ] Worker secrets set (`TURNSTILE_SECRET_KEY`, `RESEND_API_KEY`, `D1_PROBE_TOKEN`)
- [ ] Bindings present: D1 `DB`, R2 `FILES`, `[ai] AI`
- [ ] D1 migrations applied; cron schedules present on `sampada-api-example`
- [ ] `GET /api/v1/auth/verify` → 401 `{"valid":false}`
- [ ] Representative `/api/v1/*` routes → 401 unauthenticated (not 404/HTML)
- [ ] `GET /api/v1/probe/d1` with token → 200 `{"ok":true,...}`
- [ ] `https://sampada.example.com/login` → 200; CSP `connect-src` is `'self'`
