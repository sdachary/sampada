# Sampada

> Auto-loaded by OpenCode at session start. Last updated: 2026-12-23.
> Single source of developer context. The retired Rails app, Hono/TypeScript worker,
> Pages proxy, Postgres, Redis/Sidekiq, and shared Better-Auth service are no longer
> part of Sampada. See git history for pre-cutover sources and
> `docs/architecture/ARCHITECTURE.md` for the current architecture.

---

## Stack

| Layer | Technology |
|-------|-----------|
| API | Native Rust Cloudflare Worker `sampada-api-example` (`worker/`), 159 routes |
| Database | Cloudflare D1 `sampada-db-example` (SQLite), migrations `0001`–`0013` |
| File storage | Cloudflare R2 `sampada-storage` (backups / documents) |
| Auth | Passkeys primary + magic-link/OTP recovery (Resend); sessions in D1 |
| Frontend | React 19 + Vite SPA (`frontend/`), hand-rolled CSS, recharts + lucide-react |
| Hosting | Cloudflare Pages `sampada.example.com`; same-origin `/api/v1/*` route to the Rust worker |
| Background | Worker Cron Triggers (`sampada-api-example`): FX sync, snapshots, deletion checks |

---

## Architecture

Hosted, free-forever, multi-tenant personal-finance SaaS ("debt → zero → wealth").
The SPA calls `/api/v1/*` same-origin; the custom-domain route sends it directly
to the Rust worker. There is no Pages proxy, Hono worker, long-lived origin
server, VM, or shared auth service in the request path.

```
Browser → Cloudflare Pages SPA → /api/v1/* (route) → Rust Worker → D1 / R2 / AI / Resend
```

DPDP compliance is built in (consent records, erasure with 48h cancel window —
the Worker cron anonymizes data after the window; hard-delete is a backlog item —
grievance, full export). Secrets (`TURNSTILE_SECRET_KEY`, `RESEND_API_KEY`,
`D1_PROBE_TOKEN`) live in Worker secrets / SOPS only — never in git, wikis, or Notion.

Architecture: `docs/architecture/ARCHITECTURE.md`. Design system: `DESIGN.md` (root).
Feature history: `docs/CHANGELOG.md`. Open findings: `SAMPADA_UAT_TRACKER.md`.

---

## Key Decisions

| Decision | Choice | Rationale |
|----------|--------|-----------|
| Backend | Native Rust Cloudflare Worker (D1 + R2 + Workers AI) | Full `/api/v1/*` + crons on one Worker; Hono/oradb retired |
| Auth | Passkeys + magic-link recovery, D1 sessions | One session store, no homelab VM in the auth path |
| Frontend | React 19 SPA (Vite, hand-rolled CSS, no UI kit) | See `docs/frontend-decision.md` (historical: written pre-cutover) |
| Hosting | Cloudflare edge (Pages + Workers) | No long-lived process to operate |
| Pricing | Free forever | Non-profit finance tool |
| Consent | Opt-in per feature | DPDP §6 |
| DPDP | Live (consent/erasure/grievance/full-export) | Finance data = MEDIUM risk |
| Web push | **Won't Do (2026-09-12)** | Email reminders cover due dates; do not resurrect |

---

## Routes / API surface

The Rust worker serves `/api/v1/*` via `worker/src/routes.rs`; handlers run the
origin guard and `extractors::get_auth_user`. Unauthenticated requests return `401`.

- **Auth**: `/auth/me`, `/auth/profile`, `/auth/passkeys/*`, `/auth/magic-link/{request,verify}`
- **DPDP**: `/dpdp/{consent,erasure,cancel-deletion,full-export,grievance,deletion-requests}`
- **Financial**: `debts` (+`simulate`), `payoff_plans`, `insurance_policies`, `portfolios` (+`rebalance`,`prices`), `investments`, `goals`, `dividend_sips`, `journey`, `net_worth_snapshots`, `recurring_expenses`
- **Tracking**: `transactions` (+`monthly_totals`,`bulk_create`), `budgets` (+`overview`), `budget_categories`, `dashboard` (+`projection`), `reports/*`, `exports/*`
- **Collaboration**: `households` (+members/invite/accept/decline/dashboard), `trips` + nested members/expenses/settlements
- **Chat**: `conversations` + nested `messages`
- **Misc**: `ai_settings`, `notifications` (+`mark_all_read`), `api_credentials`, `feature_flags`, `onboarding/{snapshot,complete}`
- **Tax**: `tax/profile` (GET/PUT — the income-tax simulator's saved profile: JSON in `settings`, key `tax_profile`; no dedicated table)
- **Ops**: `GET /api/v1/probe/d1` (authenticated D1 probe for Gatus)

---

## Schema

D1 tables are defined in `worker/migrations/0001_initial.sql` (`0002`–`0007` add
later features): `users`, `sessions`, `magic_links`, `webauthn_credentials`,
`transactions`, `budgets`, `budget_categories`, `debts`, `goals`, `portfolios`,
`holdings`, `investments`, `dividend_sips`, `journeys`, `net_worth_snapshots`,
`insurance_policies`, `recurring_expenses`, `currencies`, `exchange_rates`,
`households`, `household_memberships`, `trips` (+ nested tables), `conversations`,
`messages`, `notifications`, `consent_records`, `deletion_requests`, `grievances`,
`api_credentials`, `tenants`, `active_storage_*`.

---

## Coding Conventions

- **Style**: Rust in `worker/src/routes/*.rs`, 4-space indent; React JSX in `frontend/src/`.
- **Routes**: registered in `worker/src/routes.rs` via `route!(handler)`; auth via
  `extractors::get_auth_user`; SQLite via `sqlx` against the D1 `DB` binding.
- **Testing**: `cargo test --lib` + `rust-anything` leaf-port gates in `worker/`;
  node:test + Playwright + Lighthouse CI in `frontend/`.
- **Git**: commits prefixed `sampada: <summary>`, feature branches, PRs to `main` (protected).
- **Files to avoid editing**: `node_modules/`, `dist/`, generated migrations already applied.

---

## Environment Variables / Secrets

See `.env.example`. Production secrets are Worker secrets / SOPS, never committed:

- `TURNSTILE_SECRET_KEY` — Turnstile verification for magic-link requests
- `RESEND_API_KEY` — transactional email
- `D1_PROBE_TOKEN` — shared secret for the read-only `/api/v1/probe/d1` probe

Frontend leaves `VITE_API_URL` empty so all calls are same-origin `/api/v1/*`.

---

## Security posture

| Measure | Status |
|---------|--------|
| Auth | Passkeys + magic-link (Turnstile), D1 sessions in `sampada_session` cookie |
| Authorization | Per-user ownership scoping + household role checks in Worker |
| Rate limiting | Edge honeypot in Pages proxy + origin guard on every router |
| Headers | CSP / HSTS / XFO / nosniff via CF Pages `_headers` (connect-src `'self'`) |
| TLS | HTTPS at Cloudflare edge; no plaintext origin hop |
| Secret scanning | gitleaks in CI; secrets in Worker secrets / SOPS |
| DPDP | consent/erasure/grievance/full-export live; legal copy in `frontend/public/privacy.html` |

---

## External Dependencies

| Service | Purpose | Data Shared |
|---------|---------|-------------|
| Cloudflare Workers / D1 / R2 | API, database, file storage | All user data |
| Resend | Transactional email (magic links / notifications) | Email address |
| Cloudflare Turnstile | Abuse protection on magic-link request | IP, request metadata |
| Market data / FX | Yahoo Finance (via cron/router) | Symbol lookups only |
| AI providers (BYOK) | Per-user configured endpoint | Whatever the user's prompt contains |

No Sampada data or routes remain on oradb (verified: no Sampada DB/schema, no Caddy routes, 0 Sampada shared-auth rows).

---

## Deployment

- Worker: build the wasm and deploy from `worker` (`sampada-api-example`).
- Frontend: `npm run build` in `frontend/`, deployed by Pages Git integration from `main`.
- Health: `curl https://sampada.example.com/api/v1/auth/verify` → 401 `{"valid":false}`.
- Runbook: `docs/deployment/DEPLOYMENT.md`.

---

## Session History

- **2026-11-19**: Serverless cutover complete — ported all remaining `/api/v1/*` routers to Worker/D1 (goals, households, trips, conversations, dpdp, exports, notifications); removed oradb/Better-Auth/Rails references from frontend, config and docs; deleted the decommissioned Rails tree. Test data wiped for fresh signups. oradb verified clean.
- **2026-09-25**: v2.6.0 cleanup — recurring expense auto-log, net-worth overview, budget-health strip, auth form dedupe, inline-style sweep; full Rails backend suite green (413 examples). Docs MASTER_SPEC + IMPLEMENTATION_PLAN archived.
- **2026-09-12**: Docs sweep — merged MAP + CONVENTIONS into this file, dropped superseded docs, refreshed README/ARCHITECTURE to Rails 8.1 API-only + React SPA reality.
- **2026-09-11**: SPA legal pages (DPDP privacy + ToS) + cookie banner added.
- **2026-09-05 → 09-11**: UAT (SAMPADA_UAT_TRACKER.md) — SEC/REL findings verified and fixed; Rails 7.2 → 8.1.3.1 upgrade.
- **2026-08-11**: v2.5.0 — quick-log expense entry, offline read-only indicator.
- **2026-08-08**: v2.4.0 — insurance tracker, onboarding tour, trip settlement math, Recharts.
- **2026-06-20**: Phases 15/16 — Docker/India deployment, Trip mode (pre-cutover).
- **2026-06-12**: DPDP compliance overhaul (pre-cutover).
