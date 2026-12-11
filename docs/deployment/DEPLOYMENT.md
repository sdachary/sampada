# Deploying Sampada

Sampada runs entirely on Cloudflare: a Hono Worker (`sampada-api-production`)
with D1 + R2 bindings, a native Rust auth Worker (`sampada-api-rust`), and a
React SPA on Cloudflare Pages (`sampada.vayalabs.in`). There is no VM, Docker
host, Postgres, Redis, or self-managed auth service.

Production identifiers:

- Worker (app routes): `sampada-api-production`
- Worker (auth routes): `sampada-api-rust`
- Rust auth route: `sampada.vayalabs.in/api/v1/auth/*`
- Rust workers.dev URL: `https://sampada-api-rust.sdachary-582.workers.dev`
- D1 database: `sampada-db`
- R2 bucket: `sampada-storage`
- Pages project: `sampada` (`https://sampada.vayalabs.in`)
- Cloudflare account: `58282ee997b7a801c27e7d0276f9ae8e`

---

## Prerequisites

- Wrangler authenticated for the Cloudflare account (OAuth token with D1/R2/Workers/Pages scope).
- Node/npm installed in `worker/` and `frontend/`.
- Rust toolchain (`1.100.1`) with the `wasm32-unknown-unknown` target and
  `wasm-bindgen-cli 0.2.130` for the Rust auth Worker.
- Secrets available (Worker secrets / SOPS — never in git): `TURNSTILE_SECRET_KEY`,
  `RESEND_API_KEY`, `D1_PROBE_TOKEN`.

---

## Deploy the Worker

```bash
cd worker
npx tsc --noEmit          # type check
npm test                  # Vitest suite
npm run deploy            # wrangler deploy -> sampada-api-production
```

Bindings, vars and cron triggers are declared in `worker/wrangler.toml`. Set or
rotate secrets with:

```bash
npx wrangler secret put TURNSTILE_SECRET_KEY
npx wrangler secret put RESEND_API_KEY
npx wrangler secret put D1_PROBE_TOKEN
```

Migrations are forward-only; apply with `npm run db:migrate:remote`.

> D1 note: run D1 commands with the Wrangler OAuth token from
> `~/.config/.wrangler/config/default.toml`. The SOPS Cloudflare token is not
> authorized for D1 (`7403 account not valid`). Clear `CLOUDFLARE_API_TOKEN` /
> `CLOUDFLARE_ACCOUNT_ID` from the environment when using the OAuth profile:
> `env -u CLOUDFLARE_API_TOKEN -u CLOUDFLARE_ACCOUNT_ID npx wrangler d1 ...`

---

## Deploy the Rust auth Worker

The auth routes are served by a native `worker::Router` Worker built from
`worker/rust/sampada-worker-rs`. It is a separate deployment so the TypeScript
Worker and its cron jobs stay untouched; Cloudflare routes
`sampada.vayalabs.in/api/v1/auth/*` to it, and the SPA calls that path directly
(same-origin, no Pages proxy). The TypeScript Worker serves no auth route at
all — it only reads the `sampada_session` cookie this Worker issues.

```bash
cd worker/rust/sampada-worker-rs
cargo build --release --lib --target wasm32-unknown-unknown
wasm-bindgen --target bundler --out-dir build \
  target/wasm32-unknown-unknown/release/sampada_worker_rs.wasm
npx wrangler deploy                      # -> sampada-api-rust
```

`build/shim.mjs` is the Workers entry point. It must export **both** a named
`fetch` and a default `{ fetch }` — a bundle with only a named export serves
Cloudflare's "There is nothing here yet" page.

Secrets for this Worker (set them from a decrypted secret store, never a shell
literal in a repo or a log):

```bash
npx wrangler secret put RESEND_API_KEY
npx wrangler secret put TURNSTILE_SECRET_KEY
```

> The Rust Worker uses `sqlx_d1::D1Connection`, not a `sqlx::Pool` — a `Pool`
> calls `Instant::now()`, which panics on `wasm32-unknown-unknown`.

---

## Deploy the Frontend

```bash
cd frontend
npm run build             # -> dist/
npx wrangler pages deploy dist --project-name sampada
```

Configuration:

- `VITE_API_URL=/api/worker` (same-origin; no backend hostname baked into the build).
- Pages Function `frontend/functions/[[path]].js` proxies `/api/worker/*` to the
  Worker using binding `WORKER_URL`, and hard-404s the retired `/api/auth/*`.
  If `WORKER_URL` is missing, `/api/worker/*` returns `502 Worker origin not configured`.
- Security headers are in `frontend/public/_headers`.

---

## Verify

```bash
# Worker health via the Pages proxy (the Worker custom domain is intentionally absent)
curl -s https://sampada.vayalabs.in/api/worker/up
# => {"status":"ok","service":"sampada-api","rust":["otp","session","crypto"]}

# Auth-gated route returns 401 without a session (proves the router is mounted)
curl -s -o /dev/null -w '%{http_code}\n' https://sampada.vayalabs.in/api/worker/api/v1/goals
# => 401

# Rust auth Worker health
curl -s -o /dev/null -w '%{http_code}\n' https://sampada-api-rust.sdachary-582.workers.dev/up
# => 200

# The Rust Worker owns the auth route on the custom domain
curl -s -o /dev/null -w '%{http_code}\n' https://sampada.vayalabs.in/api/v1/auth/me
# => 401

# The TypeScript Worker serves no auth route any more
curl -s -o /dev/null -w '%{http_code}\n' https://sampada.vayalabs.in/api/worker/api/v1/auth/verify
# => 404

# Frontend + headers
curl -s -o /dev/null -w '%{http_code}\n' https://sampada.vayalabs.in/login       # => 200
curl -sI https://sampada.vayalabs.in/ | grep -i content-security-policy
```

For authenticated checks, use a real session cookie from a passkey/magic-link
sign-in; do not create test users in production (signups must stay clean for UAT).

---

## Rollback

- **Frontend:** Cloudflare Pages → previous build.
- **Worker:** `npx wrangler deployments list` then `npx wrangler rollback` in `worker/`.
- **Rust auth Worker:** `npx wrangler rollback` in `worker/rust/sampada-worker-rs/`.
- **Database:** D1 migrations are forward-only; hotfix via a new migration.
- **Data:** R2 `sampada-storage` objects and D1 exports are retained as rollback data;
  no objects are purged.

---

## Production Checklist

- [ ] Worker secrets set (`TURNSTILE_SECRET_KEY`, `RESEND_API_KEY`, `D1_PROBE_TOKEN`)
- [ ] Rust auth Worker secrets set (`RESEND_API_KEY`, `TURNSTILE_SECRET_KEY`)
- [ ] Pages binding `WORKER_URL` set to the Worker origin
- [ ] D1 migrations applied (`npm run db:migrate:remote`)
- [ ] `GET /api/worker/up` returns ok
- [ ] Rust auth Worker `GET /up` returns 200 and `GET /api/v1/auth/me` returns 401
- [ ] Representative `/api/v1/*` route returns 401 unauthenticated (not 404)
- [ ] `https://sampada.vayalabs.in/login` returns 200
- [ ] CSP `connect-src` is `'self'` (no external API host)
- [ ] No test users/rows created in production after the UAT data wipe
