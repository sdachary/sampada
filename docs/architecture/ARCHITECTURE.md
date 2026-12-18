# Sampada Architecture

## Overview

Sampada is a **Cloudflare Worker API** behind a **React 19 SPA** built with Vite
and deployed to Cloudflare Pages. There is no Rails app, Postgres database,
Redis/Sidekiq, or shared Better-Auth service in the Sampada request path.
The retired Rails source was removed from the repo after the cutover; git history
retains it for rollback. Sampada follows a debt-first financial philosophy:
**Negative → Zero → Positive**.

The API runs on **two Workers**:

- `sampada-api-rust` — the auth surface (`/api/v1/auth/*`), a native Rust
  `worker::Router` (no Hono, no Tokio).
- `sampada-api-production` — the app API (Hono), 154 endpoints across 33 routers
  plus the cron jobs.

The Rust worker is routed at `sampada.example.com/api/v1/auth/*`; the SPA calls
it directly, same-origin. Everything else goes through the Pages proxy to the
Hono worker. Retiring the Hono worker is the full Rust port (task 346) — it
cannot be deleted while it still serves the app routes and the cron triggers.

```
Browser → https://sampada.example.com (Cloudflare Pages SPA)
              │  same-origin /api/v1/auth/*        │  same-origin /api/worker/*
              ▼                                    ▼
        Worker sampada-api-rust (Rust)     Pages Function [[path]].js
        worker::Router, webauthn-rs              │  (proxy via WORKER_URL)
        D1 sampada-db (sessions, users)          ▼
              │                        Worker sampada-api-production (Hono)
              │                              ├── D1  sampada-db      (SQLite: data)
              │                              ├── R2  sampada-storage (backups / documents)
              │                              └── Resend REST         (magic-link + notifications)
              └── Resend REST, Turnstile
```

Both workers read and write the same D1 database and share the
`sampada_session` cookie: the Rust worker issues it, the Hono worker reads it
on every app route.

## Tech Stack

| Layer | Technology |
|-------|-----------|
| App API | Cloudflare Worker, Hono 4, TypeScript (`worker/`) |
| Auth API | Cloudflare Worker, Rust (`worker/rust/sampada-worker-rs`), `worker` crate, `webauthn-rs` |
| Database | Cloudflare D1 (SQLite), migrations `0001`–`0013` |
| File storage | Cloudflare R2 (`sampada-storage`) |
| Auth | Passkeys (`webauthn-rs`) primary + magic-link/OTP recovery (Resend); D1 sessions |
| Edge abuse control | Pages Function honeypot + Turnstile on the magic-link and OTP requests |
| Background | Worker Cron Triggers (`worker/wrangler.toml`): FX sync, snapshots, deletion checks |
| Frontend | React 19 + Vite SPA (`frontend/`), Tailwind CSS 4, recharts + lucide-react |
| Rate limiting | In-memory fixed window + origin guard (Rust worker for auth, `worker/src/auth.ts` for the app routers) |
| Format Support | CSV, JSON exports |
| Testing | Vitest (Worker), cargo test (Rust), node:test + Playwright + Lighthouse CI (frontend) |

## Directory Structure

```
sampada/
├── worker/                   # Hono Worker — the app API
│   ├── src/
│   │   ├── index.ts          # route registry (mounts every app /api/v1/* router)
│   │   ├── auth.ts           # originGuard, requireAuth, rateLimit, session reader (auth routes are Rust)
│   │   ├── api/              # one router per resource (debts, goals, dpdp, ...)
│   │   ├── jobs/             # cron jobs (comms/deletions, FX, snapshots)
│   │   └── email.ts          # Resend REST wrapper
│   ├── migrations/           # D1 SQL migrations (0001–0013)
│   ├── wrangler.toml         # sampada-api-production, D1/R2 bindings, vars, crons
│   ├── rust/                 # the Rust crates
│   │   ├── sampada-worker-rs/    # the auth worker (worker::Router)
│   │   ├── otp-string-rs/        # leaf crates gated into the Hono worker
│   │   ├── session-string-rs/
│   │   ├── decrypt-string-rs/
│   │   ├── encrypt-string-rs/
│   │   └── vendor/               # patched crates (webauthn-rs-core: the wasm clock fix)
│   └── vitest tests
├── frontend/                 # React 19 SPA (Vite)
│   ├── src/                  # pages/ components/ lib/ styles/
│   ├── public/               # _headers (CSP/HSTS), sw.js, manifest, legal pages
│   ├── functions/[[path].js  # /api/worker/* proxy; /api/auth/* hard-404
│   ├── wrangler.toml         # Cloudflare Pages config
│   └── vite.config.js        # dev proxy: /api/worker → :8787, /api/v1/auth → :8788
└── docs/                     # architecture, roadmap, operations docs
```

## Data Model

D1 schema is defined in `worker/migrations/0001_initial.sql` (`0002`–`0013` add
indexes and later features).

- **Core financial**: users, debts, payoff plans, portfolios, holdings, investments,
  dividend SIPs, recurring expenses, insurance policies, journeys, net-worth snapshots,
  transactions, budgets, budget categories, **cash accounts** (`0012` — the balance is
  **derived** from the ledger, never stored; a transfer is one transaction carrying
  both `account_id` and `transfer_account_id`)
- **Multi-currency**: currencies, exchange rates (cached, 6h refresh)
- **Collaboration**: households, household memberships (owner/admin/member/viewer),
  trips + trip members/expenses/settlements/categories
- **AI chat**: conversations, messages
- **DPDP / compliance**: consent records, deletion requests, grievances
- **Supporting**: notifications, API credentials, webauthn credentials, magic links,
  active_storage blobs/attachments, statement imports, recurring detections

## Key Modules

- `debt` routers — avalanche/snowball payoff and simulation
- `portfolio` routers — holdings, prices, rebalance
- `accounts` routers — cash accounts with **derived** balances, transfers, and the cash
  leg of net worth (`worker/src/networth.ts` is the single snapshot writer, shared by
  the nightly job and the inline journey snapshot)
- `reports` + `exports` — CSV/JSON downloads and full DPDP export
- `goals` — projection + risk comparison
- `households` — aggregated dashboard; role-scoped invites (pending accept/decline)
- `trips` — simplified settlement math
- `dpdp` — consent, erasure (48h cancel window; anonymizes, does not hard-delete),
  grievances
- `jobs/comms` — cron-driven deletion processing and notifications

## Auth & Security

- Sessions live in D1 (`sessions` table) via the `sampada_session` cookie; passkeys
  are the primary sign-in. Magic-link and OTP recovery verify Turnstile, store a
  hashed single-use token with ~10 min TTL, and send via Resend.
- The Rust worker owns the auth routes; `worker/src/auth.ts` keeps the origin
  guard, the session reader that every app router runs (`requireAuth`) and the
  rate limiter.
- `webauthn-rs-core` is vendored at `worker/rust/vendor/webauthn-rs-core` and
  patched with `[patch.crates-io]`: it reads the clock with
  `std::time::SystemTime::now()`, which **panics on `wasm32-unknown-unknown`**
  (no OS clock) and made `POST /api/v1/auth/register/finish` a 500. The patch
  uses `crypto_glue::time::now()` (JavaScript `Date.now()` on wasm), which is
  upstream's own fix (kanidm/webauthn-rs PR #607) — unreleased, so the crate
  is vendored until it ships. Drop the patch and the directory when it does.
- The two workers are one system: a session issued by the Rust worker is readable
  by the Hono worker, and the cookie name is a shared constant.
- Secrets (`TURNSTILE_SECRET_KEY`, `RESEND_API_KEY`, `D1_PROBE_TOKEN`) are Worker
  secrets / SOPS only — never in git, wikis, or Notion.
- Frontend security headers (CSP, HSTS, XFO, nosniff) are in `frontend/public/_headers`.
  CSP `connect-src` is same-origin (`'self'`) plus Sentry; no external API host.

## Configuration

Worker bindings and vars are in `worker/wrangler.toml` (D1 `sampada-db`, R2
`sampada-storage`, cron triggers) and `worker/rust/sampada-worker-rs/wrangler.toml`
(D1, auth vars). Frontend uses the same-origin default `VITE_API_URL=/api/worker`;
Pages binding `WORKER_URL` points at the Worker and is load-bearing (missing →
`502 Worker origin not configured`). See `.env.example`.

## Deployment

- App Worker: `cd worker && npm run deploy` (`sampada-api-production`).
- Auth Worker: build the wasm and deploy from `worker/rust/sampada-worker-rs`
  (`sampada-api-rust`) — see `docs/deployment/DEPLOYMENT.md`.
- Frontend: `npm run build` in `frontend/`, deploy the directory to Cloudflare Pages
  (`sampada.example.com`).
- Health: `GET /api/worker/up` through the Pages proxy →
  `{"status":"ok","service":"sampada-api"}`.
- Local dev: the Hono worker on `:8787`, the Rust worker on `:8788`, both sharing
  one local D1 (`--persist-to ../../.wrangler/state`); `scripts/clean-local.sh`
  clears the local state and the caches.
- Backups: R2 `sampada-storage` objects and D1 exports are retained for rollback.
- See `docs/deployment/DEPLOYMENT.md` for the runbook.
