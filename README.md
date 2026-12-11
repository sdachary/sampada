<div align="center">


### Zero is better than negative.

**A free-forever, hosted personal finance web app that takes you from debt → zero → wealth.**

[![License: Apache 2.0](https://img.shields.io/badge/License-Apache--2.0-blue.svg)](LICENSE)
[![Cloudflare Workers](https://img.shields.io/badge/Cloudflare-Workers-F68220?logo=cloudflare&logoColor=white)](https://workers.cloudflare.com/)
[![React](https://img.shields.io/badge/React-19-61DAFB?logo=react&logoColor=black)](https://react.dev/)
[![Hosted](https://img.shields.io/badge/Hosted%20SaaS-free%20forever-2fa39a)](https://sampada.vayalabs.in)
[![PRs Welcome](https://img.shields.io/badge/PRs-welcome-brightgreen.svg)](docs/contributing/CONTRIBUTING.md)

[Features](#what-is-sampada) · [Why Sampada](#why-sampada-vs-other-finance-apps) · [Architecture](#architecture) · [Project Structure](#project-structure) · [Contributing](#contributing)

</div>

---

## What is Sampada?

Most finance apps are either budgeting tools *or* investment dashboards — rarely both, and never in a defined order. Sampada is the full arc, with one rule baked into the product philosophy:

> **Clear your liabilities before building wealth.**

```
Negative   →    Zero    →   Positive
(in debt)      (free)       (wealthy)
```

The app never blocks you from doing whatever you want with your money — but debt-freedom progress is always front and center on the dashboard, and the journey view keeps debt payoff, net worth and your monthly investment goal on one timeline.

### Core capabilities

- 💳 **Debt payoff tracker** — loans, EMIs, avalanche/snowball strategies, month-by-month payoff simulation
- 📈 **Dividend SIP planner** — track monthly contributions with a 4% annual-income projection and a SIP calendar (stock picking is not implemented)
- 🔄 **Portfolio rebalancing (v2)** — buy-only contribution engine: position/sector caps, min-order guard rails, a reason chip on every suggestion, CSV import, holdings drawer, and one-click compare with v1
- 💰 **Net-worth overview** — net worth, total debt and investments with recent snapshots on the dashboard
- 🗂️ **Budgets** — monthly per-category limits with usage tracking and on-track status
- 🔔 **Recurring expense reminders** — EMI/subscription calendar, never miss a due date; recurring expenses auto-log their transaction on the due date, and reminders go out by email and web push
- ⚡ **Quick-log** — floating action button + bottom sheet to record an expense in seconds; type `₹500 groceries` and the amount and income/expense type are detected locally, with your own description→category rules filling the category
- 📴 **Offline read-only mode** — cached data stays visible; edits are disabled until you reconnect
- 🤖 **AI assistant (BYOK, opt-in)** — off until you add your own key; OpenAI, Gemini, Grok or OpenRouter presets, or any OpenAI-compatible endpoint (including a local one)
- 🌍 **Multi-currency** — 32 currencies, auto exchange rates, international exchanges (NYSE, NASDAQ, LSE, TSE, ASX, and more)
- 🇮🇳 **Built for Indian markets** — native NSE/BSE support, EMIs, SIPs, ₹ throughout
- 🔍 **Anomaly detection** — flags unusual spending and budget breaches automatically
- 📊 **Reporting & export** — CSV/JSON export, annual report with a tax estimate, goal-progress charts
- 👨‍👩‍👧‍👦 **Household sharing** — multi-user households with role-based access and a shared family dashboard
- ✈️ **Trip expense splitting** — group travel with simplified debt settlement
- 🛡️ **Insurance tracker** — health/term-life/vehicle policies with premium and renewal tracking
- 🎓 **Onboarding tour** — 3-number money snapshot, skippable checklist, plain-language glossary
- 🛡️ **DPDP compliance** — granular consent, data export, erasure requests, grievance redressal

<details>
<summary><b>Release history (v0.1 → today)</b></summary>

| Version | Milestone |
|---|---|
| v0.1 | First release — web app foundation (the Rails stack, since replaced by the Hono Worker) |
| v0.2 | Debt Payoff Module (avalanche/snowball, EMI calendar) |
| v0.3 | Dividend SIP Planner (monthly contribution + income projection) |
| v0.4 | Portfolio Rebalancing (Modern Portfolio Theory) |
| v0.5 | Recurring Expense Tracker (calendar + notifications) |
| v1.0 | Security audit & standalone architecture |
| Phase 5 | Legacy Rails-era optimization — superseded by the Worker cutover (2026-11) |
| Phase 6 | Route registry cleanup — one `worker/src/index.ts` mounts every `/api/v1/*` router |
| Worker cutover | Rails app deleted; the full `/api/v1/*` surface runs on the Hono Worker + D1, with the auth routes now on the native Rust worker |
| v2.0 | Multi-Currency & International Markets (32 currencies, live exchange rates) |
| v2.1 | Advanced AI — chat assistant, cash flow forecasting, anomaly detection; user-defined category rules |
| v2.2 | Reporting & Export — CSV/JSON, annual reports, goal charts |
| v2.3 | Collaboration & Sharing — households, member roles, family dashboard |
| v2.4 | Onboarding tour, Insurance tracker, trip settlement math, Recharts |
| v2.5 | Quick-log expense entry, offline read-only indicator |
| v2.6 | Recurring auto-log on due date, net-worth overview, budget health strip, UI dedup + CSS sweep |
| UI modernization | Design tokens, self-hosted fonts, motion foundation, primitive components + dev styleguide, responsive app shell, themed charts, lazy Canvas-2D coin hero, CI quality gates (#27) |
| Rebalance v2 | Buy-only contribution engine with guard rails, reason chips, CSV import, holdings drawer, sector caps, V1 compare (#27) |
| Reliability | Landing white-page crash fixed (static icon map); mount smoke test hard-gated in CI (#28–#30) |

</details>

---

## Why Sampada? (vs. other finance apps)

| Feature | **Sampada** | YNAB | Mint† | Empower | Rocket Money |
|---|---|---|---|---|---|
| **Free forever (hosted)** | ✅ | ❌ ~$15/mo | Was free | Freemium | Freemium |
| **Debt-first philosophy** | ✅ Core | Partial | ❌ | ❌ | ❌ |
| Multi-currency | ✅ 32 currencies | ❌ | ❌ | ❌ | ❌ |
| International exchanges | ✅ NYSE/NASDAQ/LSE/TSE | ❌ | ❌ | ❌ | ❌ |
| Indian markets (NSE/BSE) | ✅ Built-in | ❌ | ❌ | ❌ | ❌ |
| NL quick-log entry | ✅ type *"₹500 groceries"* | ❌ | ❌ | ❌ | ❌ |
| Anomaly detection | ✅ 3-sigma algorithm | ❌ | ❌ | ❌ | ❌ |
| Cash flow forecasting | ✅ 12-month projection | ❌ | ❌ | ✅ | ❌ |
| Household sharing | ✅ Multi-user | ❌ | ❌ | ❌ | ✅ |
| BYOK AI (opt-in) | ✅ OpenAI/Gemini/Grok/OpenRouter + custom endpoint | ❌ | ❌ | ❌ | ❌ |
| Custom OpenAI-compatible endpoint | ✅ e.g. local Ollama via `ai_uri` | ❌ | ❌ | ❌ | ❌ |
| Open source (Apache 2.0) | ✅ | ❌ | ❌ | ❌ | ❌ |
| Portfolio rebalancing | ✅ | Limited | Basic | ✅ | ❌ |
| SIP planning | ✅ | ❌ | ❌ | ❌ | ❌ |
| Reporting & export | ✅ CSV/JSON/annual | ✅ | ❌ | ✅ | ✅ |
| DPDP compliance | ✅ Built-in (GDPR described in the privacy policy) | ❌ | ❌ | ❌ | ❌ |

<sub>† Mint shut down March 2024</sub>

**What makes Sampada different:**

1. **Philosophy-first** — "debt first, then wealth" isn't a feature, it's the foundation
2. **Free forever** — hosted SaaS with no subscription, no data mining, no surveillance capitalism
3. **AI is opt-in BYOK** — no AI cost for you or us until you add your own key
4. **Multi-currency from day one** — 32 currencies, live exchange rates, global market support
5. **Built for India** — NSE/BSE, EMIs, SIPs, ₹ currency, not bolted on as an afterthought
6. **Privacy-first** — DPDP compliant, granular consent, full data portability, erasure on request
7. **Community-driven** — features serve users, not shareholders

---

## The Journey

**Phase 1 — Debt Freedom.** List all loans and EMIs. Sampada suggests a payoff order — avalanche (highest interest first) or snowball (smallest balance first) — tracks monthly progress, and projects your debt-free date.

**Phase 2 — Foundation Building.** Track SIPs with a monthly contribution amount and a fixed 4% annual-income projection. Journey milestones show progress toward debt-free, ₹1 lakh net worth and your monthly SIP goal.

**Phase 3 — Income Target.** Set a monthly SIP goal and receive SIP/EMI reminders. Portfolio rebalancing stays buy-only, with position/sector caps and a reason for every suggestion.

---

## Getting Started

### For Users
Sign up at [https://sampada.vayalabs.in](https://sampada.vayalabs.in) — no installation needed.

### For Developers

The API runs on two Cloudflare Workers: the TypeScript worker serves the app routes, and a native Rust worker serves `/api/v1/auth/*`. The frontend is a Vite SPA on Cloudflare Pages.

```bash
# Worker — the app API (terminal 1)
cd worker
npm ci
npx wrangler dev                       # http://localhost:8787
curl http://localhost:8787/up          # => {"status":"ok","service":"sampada-api","rust":[...]}

# Rust auth worker (terminal 2) — its own wrangler.toml, its own port
cd worker/rust/sampada-worker-rs
cargo build --release --lib --target wasm32-unknown-unknown
wasm-bindgen --target bundler --out-dir build target/wasm32-unknown-unknown/release/sampada_worker_rs.wasm
npx wrangler dev --persist-to ../../.wrangler/state --var ENVIRONMENT:development
# => http://localhost:8788

# Frontend (terminal 3)
cd frontend
npm ci
npm run dev    # http://localhost:5173 — /api/worker → :8787, /api/v1/auth → :8788
```

The two workers share **one local D1**: `--persist-to ../../.wrangler/state` points
the Rust worker at the same `.wrangler/state` directory the TypeScript worker
uses, so the session the Rust worker writes is the session the TypeScript
worker reads. Apply the schema once, from the worker directory:

```bash
cd worker && npm run db:migrate:local
```

`ENVIRONMENT=development` in dev makes the Turnstile check open (no secret
configured); in production it fails closed.

The Rust auth worker has its own config and is deployed separately from `worker/`.
That build needs the `wasm32-unknown-unknown` target and `wasm-bindgen-cli` 0.2.130 (the version pinned in `Cargo.lock`). See `.env.example` and `docs/deployment/DEPLOYMENT.md` for configuration and deploy.

Most of the work happens in the cloud, so the laptop does not need to carry
local dev data or build caches. Clear them whenever:

```bash
./scripts/clean-local.sh          # local D1/state, cargo target (~5 GB), build output
./scripts/clean-local.sh --all    # also drop node_modules (npm ci to restore)
```

---

## AI Assistant — Bring Your Own Key

AI is **off by default**. Pick a provider and add your own key under **Settings → AI Assistant**.

| Provider | Default model | Notes |
|---|---|---|
| **OpenAI** | `gpt-4o-mini` | Paid |
| **Gemini** | `gemini-1.5-flash` | Paid / provider free tier |
| **Grok** | `grok-beta` | Paid |
| **OpenRouter** | `openai/gpt-4o-mini` | Change the model to pick another provider's model |
| **Custom endpoint** | You choose | Set `ai_uri` + `ai_model` to any OpenAI-compatible endpoint, including a local Ollama server |

---

## Architecture

Sampada is a **Cloudflare Workers API** (Hono/TypeScript + a native Rust auth worker, D1 + R2) + **React 19/Vite SPA frontend**, deployed as a hosted SaaS at the edge. There is no VM, Postgres, Redis, or shared auth service.

| Layer | Stack |
|---|---|
| **Frontend** | React 19, Vite 8, React Router 7, Tailwind CSS 4 + design tokens, motion (LazyMotion) animations, Recharts 3, lucide-react, lazy Canvas-2D coin hero (no WebGL chunk) |
| **API** | Cloudflare Worker `sampada-api-production` (Hono 4 + TypeScript) for app routes; native Rust worker `sampada-api-rust` (`worker` crate, `worker::Router`) for `/api/v1/auth/*` on `sampada.vayalabs.in` and at `https://sampada-api-rust.sdachary-582.workers.dev` |
| **Rust auth port** | `worker/rust/sampada-worker-rs` — WebAuthn registration/authentication, sessions, magic link, OTP, Resend email and Turnstile; D1 via `sqlx-d1`; deployed with its own `wrangler.toml` |
| **Database** | Cloudflare D1 (SQLite), migrations in `worker/migrations/` |
| **File storage** | Cloudflare R2 (`sampada-storage`) for backups / documents |
| **Background jobs** | Worker Cron Triggers — deletion checks (every 30 min), price refresh, FX sync (6-hourly), market data import, backups, net-worth snapshots, reminders, security checks |
| **Auth** | Passkeys primary + magic-link/OTP recovery; D1 sessions, Resend delivery and Turnstile abuse control — all on the Rust worker. The TypeScript worker no longer serves auth: it only reads the `sampada_session` cookie the Rust worker issues. |
| **AI** | BYOK chat assistant — OpenAI / Gemini / Grok / OpenRouter presets or any OpenAI-compatible endpoint; off by default |
| **Multi-currency** | Exchange rates from Yahoo Finance, cached in D1, refreshed every 6 hours |
| **Export** | CSV and JSON export across all financial modules |
| **Households** | Multi-user sharing with role-based access control |
| **DPDP Compliance** | Granular consent, full data export, erasure workflow, grievance redressal |
| **Testing** | Worker: Vitest + `tsc --noEmit`; frontend: oxlint, node --test, Playwright |
| **CI gates** | gitleaks, worker type-check + Vitest, Rust leaf-port parity/cargo gates; frontend size-limit, Lighthouse CI, mount smoke test (hard gate), axe + visual smoke (warn only) |
| **Deployment** | Workers via `wrangler deploy` (TypeScript in `worker/`, Rust in `worker/rust/sampada-worker-rs/`); SPA via Cloudflare Pages (`sampada.vayalabs.in`) |

---

## Project Structure

```
sampada/
├── .github/                    # CI/CD workflows
├── worker/                     # Cloudflare Workers — TS app routes + Rust auth
│   ├── src/
│   │   ├── index.ts            # route registry (mounts every /api/v1/* router)
│   │   ├── auth.ts             # originGuard, requireAuth, session reader (auth routes are Rust)
│   │   ├── api/                # one router per resource (debts, goals, dpdp, …)
│   │   ├── jobs/               # cron dispatch: backup, comms, data (FX/rates), maintenance, queue
│   │   └── email.ts            # Resend REST wrapper
│   ├── migrations/             # D1 SQL migrations (0001–0012)
│   ├── rust/                   # Native Rust ports + the auth Worker
│   │   ├── otp-string-rs/ session-string-rs/ decrypt-string-rs/ encrypt-string-rs/
│   │   └── sampada-worker-rs/  # Rust auth worker: src/, build/, wrangler.toml
│   ├── scripts/                # build-rust-web.sh, check-rust-parity.mjs (used by CI)
│   ├── wrangler.toml           # bindings, vars, cron triggers
│   └── vitest tests            # colocated: worker/src/**/*.test.ts
├── frontend/                   # React 19 + Vite SPA (Cloudflare Pages)
│   ├── src/
│   │   ├── pages/              # Route pages (Dashboard, Debts, Portfolio, …)
│   │   ├── components/         # Shared UI components
│   │   │   └── ui/             # Design primitives (Button, Card, Stat, …)
│   │   ├── lib/                # api.js, chartTheme, motion-primitives, amounts
│   │   ├── landing/hero3d/     # Canvas-2D coin hero (landing page only, no WebGL)
│   │   └── App.jsx             # Router + page transitions
│   ├── public/                 # Static assets, SW, legal pages, _headers
│   ├── functions/              # Cloudflare Pages Functions (/api/worker proxy)
│   ├── test/                   # Playwright tests
│   ├── package.json
│   ├── vite.config.js
│   ├── wrangler.toml
│   └── lighthouserc.json
├── docs/                       # All documentation
│   ├── architecture/           # ARCHITECTURE.md, system design, ADRs, master specs
│   ├── api/                    # API/provider configuration docs
│   ├── deployment/             # Deployment guides, runbooks
│   ├── design/                 # Design system + UI specs (the UAT tracker is under operations/)
│   ├── legal/                  # Privacy + DPDP docs (privacy.html/terms.html live in frontend/public/)
│   ├── operations/             # Backup, performance, ops runbooks, SAMPADA_UAT_TRACKER.md
│   ├── specs/                  # Product/technical specs
│   ├── CHANGELOG.md            # Version history
│   ├── CONTEXT.md              # AI agent context
│   └── roadmap-updated.md      # Product roadmap
├── LICENSE
├── .env.example
├── .gitignore
├── .gitleaks.toml
├── opencode.json
└── VERSION
```

---

## Roadmap

Full plan: [`docs/roadmap-updated.md`](docs/roadmap-updated.md). Everything already shipped is in the [release history](#what-is-sampada) above.

**Upcoming (no locked date):**

- 🔜 **Passkey UX polish** — WebAuthn passkeys are live; platform-biometric prompts are not yet wired

**Recently shipped:**

- ✅ **Web push notifications** — VAPID subscribe/send, SIP/EMI reminder jobs and a Settings toggle (the earlier "won't do" note is obsolete)
- ✅ **PWA polish** — offline caching + offline mutation queue with idempotent replay (#54/#55)

---

## Why Open Source?

1. **Your data stays yours** — open source, Apache 2.0, you can self-host if you want
2. **Audit your finances** — full transparency, inspect the code that handles your money
3. **No vendor lock-in** — fork it, modify it, host it forever
4. **Community-driven** — features serve users, not shareholders
5. **Apache 2.0 licensed** — permissive open-source license, free to use and modify
6. **BYOK AI, no forced subscription** — the AI assistant is off by default and runs on your own key; no hosted plan gates it
7. **Contribute back** — add exchange support, improve debt algorithms, share with everyone

---

## Contributing

Read [`docs/contributing/CONTRIBUTING.md`](docs/contributing/CONTRIBUTING.md) before opening a PR.

The short version: contributions should serve the philosophy — debt first, then wealth. Features that undermine that priority won't be merged, regardless of technical quality.

---

## License

This project is licensed under the Apache License 2.0 — see the [LICENSE](LICENSE) file for details.

---

<div align="center">

*Sampada (संपदा) means wealth in Sanskrit.*
*The name is aspirational — but you have to get to zero first.*

</div>