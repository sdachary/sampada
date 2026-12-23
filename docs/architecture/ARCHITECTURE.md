# Sampada Architecture

## Overview

Sampada is a **native Rust Cloudflare Worker** (`sampada-api-example`) behind a
**React 19 SPA** on Cloudflare Pages. The Rust worker owns the entire `/api/v1/*`
surface (159 routes) and the cron jobs. There is no Hono/TypeScript worker, no
Pages proxy, no Rails app, no Postgres, Redis, or shared auth service. Sampada
follows a debt-first financial philosophy: **Negative → Zero → Positive**.

```
Browser → https://sampada.example.com (Cloudflare Pages SPA)
              │  same-origin /api/v1/*
              ▼
        Worker sampada-api-example (native Rust, worker::Router)
              ├── D1  sampada-db-example        (SQLite: users, sessions, financial data)
              ├── R2  sampada-storage   (backups / documents)
              ├── Workers AI            (embeddings)
              └── Resend / Turnstile REST
```

The SPA calls `/api/v1/*` with `VITE_API_URL` empty; the custom-domain route
sends those requests directly to the Rust worker. No backend hostname is baked
into the bundle.

## Tech Stack

| Layer | Technology |
|-------|-----------|
| API + cron | Cloudflare Worker, native Rust (`worker` crate, `worker::Router`, `sqlx-d1`, `webauthn-rs`) |
| Database | Cloudflare D1 (SQLite), migrations `0001`–`0013` in `worker/migrations/` |
| File storage | Cloudflare R2 (`sampada-storage`) |
| Auth | Passkeys (`webauthn-rs`) primary + magic-link/OTP recovery (Resend); D1 sessions |
| Edge abuse control | Turnstile on magic-link and OTP requests, origin guard, rate limiting |
| Background | Worker Cron Triggers (`*/30 * * * *`, `0 2,3,4,9 * * *`) |
| Frontend | React 19 + Vite SPA (`frontend/`), Tailwind CSS 4, recharts + lucide-react |
| Testing | `cargo test`, `rust-anything` case gates, `node:test` + Playwright + Lighthouse CI |

## Directory Structure

```
sampada/
├── worker/               # the Rust Worker crate (159 routes, scheduled handler)
│   ├── Cargo.toml, Cargo.lock, src/, build/
│   ├── wrangler.toml     # dev config (wrangler.production.toml is generated)
│   ├── migrations/       # D1 SQL migrations (0001–0013)
│   └── rust/             # gated Rust leaf ports + patched vendor crate
│       ├── {otp,session,decrypt,encrypt}-string-rs/
│       └── vendor/       # patched webauthn-rs-core (wasm clock fix)
├── frontend/
│   ├── src/              # pages/ components/ lib/ styles/
│   ├── public/           # _headers (CSP/HSTS), sw.js, manifest, legal pages
│   ├── wrangler.toml     # Cloudflare Pages config
│   └── vite.config.js    # dev proxy: /api/v1 → :8788
└── docs/                 # architecture, roadmap, operations docs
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

Rust route modules live in `worker/src/routes/`:

- `debts`, `payoff_plans` — avalanche/snowball payoff and simulation
- `portfolios`, `investments`, `networth` — holdings, prices, rebalance, snapshots
- `accounts` — cash accounts with **derived** balances, transfers
- `transactions`, `statement_imports` — ledger, CSV/PDF imports, exports
- `reports`, `exports` — CSV/JSON downloads and full DPDP export
- `goals` — projection + risk comparison
- `households`, `trips` — collaboration and simplified settlement math
- `dpdp` — consent, erasure (48h cancel window; anonymizes, does not hard-delete), grievances
- `dispatch`, `queue`, `jobs` — cron-driven comms, FX, snapshots, deletion sweeps

## Auth & Security

- Sessions live in D1 (`sessions` table) via the `sampada_session` cookie; passkeys
  are the primary sign-in. Magic-link and OTP recovery verify Turnstile, store a
  hashed single-use token with ~10 min TTL, and send via Resend.
- Origin guard, session reader (`AppState` / `extractors::get_auth_user`), and rate
  limiting all live in the Rust worker.
- `webauthn-rs-core` is vendored at `worker/rust/vendor/webauthn-rs-core` and
  patched with `[patch.crates-io]`: it reads the clock with
  `std::time::SystemTime::now()`, which **panics on `wasm32-unknown-unknown`**
  (no OS clock) and made `POST /api/v1/auth/register/finish` a 500. The patch
  uses `crypto_glue::time::now()` (JavaScript `Date.now()` on wasm), which is
  upstream's own fix (kanidm/webauthn-rs PR #607) — unreleased, so the crate
  is vendored until it ships. Drop the patch and the directory when it does.
- Secrets (`TURNSTILE_SECRET_KEY`, `RESEND_API_KEY`, `D1_PROBE_TOKEN`) are Worker
  secrets / SOPS only — never in git, wikis, or Notion.
- Frontend security headers (CSP, HSTS, XFO, nosniff) are in `frontend/public/_headers`.
  CSP `connect-src` is same-origin (`'self'`) plus Sentry; no external API host.

## Configuration

Dev defaults are in `worker/wrangler.toml` (D1, D1/R2/AI
bindings, crons, vars); production config is rendered into the ignored
`wrangler.production.toml` by `scripts/render-production-config.py` from an
encrypted environment file. Frontend uses the same-origin default (empty
`VITE_API_URL`); see `.env.example`.

## Deployment

- Worker: build the wasm and deploy from `worker`
  (`sampada-api-example`, route `sampada.example.com/api/v1/*`) — see
  `docs/deployment/DEPLOYMENT.md`.
- Frontend: `npm run build` in `frontend/`, deployed by Cloudflare Pages Git
  integration from `main`.
- Health: `GET /api/v1/auth/verify` → 401 `{"valid":false}` (worker live);
  `GET /up` on the Worker.
- Local dev: Rust worker on `:8788`, `frontend/vite.config.js` proxies `/api/v1`
  to it; `scripts/clean-local.sh` clears local state and caches.
- Backups: R2 `sampada-storage` objects and D1 exports are retained for rollback.
