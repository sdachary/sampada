# Changelog

All notable changes to Sampada are documented in this file.

## [Unreleased]

### Added
- **Cash accounts with derived balances** (#190, task 167): the money you hold outside investments, and what moves between those accounts — **Accounts** at `/dashboard/accounts` (sidebar **Money → Accounts**), `account_type` = `bank | cash | wallet` (a card is a liability and stays in `debts`). The balance is **derived, never stored**: `opening_balance + Σ(income) − Σ(expense) − Σ(transfers out) + Σ(transfers in)`, computed from the transaction history on every read, so it can never drift from the transactions. A **transfer** is **one** transaction row carrying both `account_id` (out) and `transfer_account_id` (in) — the money moves instead of being counted as income and expense; the API refuses a destination equal to the source, a destination that is not yours, and a currency mismatch. **Money in / money out** from an account card reuse the transaction form with the account attached; **Move** transfers between two accounts. The **cash leg is in net worth** — the dashboard, the journey page and the net-worth snapshot all count accounts, and the snapshot is now written by **one** shared implementation (`worker/src/networth.ts`) because the nightly job's copy and the inline copy had drifted. Removing an account archives it: the history stays, the account leaves the balances and the net worth. Accounts are in the DPDP full export and the CSV export. Migration `0012_cash_accounts.sql` adds the `accounts` table and `transactions.account_id` / `transactions.transfer_account_id`; existing transactions keep `account_id = NULL` (nothing is backfilled — `opening_balance` is the user's declaration of what is in the account now). **No overdraft rule**: a balance may go negative.
- **Calculator in the quick-log sheet** (#189, task 47): compose an amount on the phone — `499+120` → ₹619 — without leaving the sheet. The keypad **takes the sheet's place** rather than stacking under it, so the quick-log window never needs scrolling: at 390×844 the form is 430 px and the calculator 293 px, and at 360×640 both still fit with `scrollHeight === clientHeight`. The total is live (a malformed expression shows `—`, never a wrong number), and **Use** writes it into the amount field and returns to the form. The expression is parsed by hand — **no `eval`**, no `Function` — by `frontend/src/lib/calc.ts`: standard precedence, left-associative, one decimal point per number, division by zero refused, and the result rounded to paise once at the end (so `100/3*3` stays 100). 13 goldens in `frontend/test/calc.test.ts`. Frontend only — no backend change, no migration, no new dependency.
- **Tax estimate in the annual report** (#186, task 162): the README promised annual tax-ready reports, but `GET /reports/annual` carried no tax. Reports → Annual now shows a **Tax estimate · FY 2026-27** card — tax under the new regime and the old regime, which wins and by how much — computed from the saved tax profile with **the same `lib/tax` engine the simulator uses** (one engine, one rule pack, no server-side duplication). With no profile saved there is no number: the card says what is missing and links to the simulator rather than guessing the age band, deductions or salary flag. The profile request is fetched separately, so a missing profile cannot take the reports page down with it. Frontend only — no worker change, no migration.
- **Income-tax simulator (free)** (#185, task 147): old regime vs new regime, side by side, at `/dashboard/tax` (sidebar **Invest → Tax Simulator**, command palette entry). The rules are data, not code — `frontend/src/lib/tax/rules.ts` holds one versioned pack per financial year, and the FY 2026-27 pack carries every number read off the **Income-tax Act, 2025** (as amended by Act No. 4 of 2026, w.e.f. 1-4-2026) and cross-checked against the **Finance Bill 2026 Memorandum**: s.202 new-regime slabs and First Schedule Part I-B old-regime slabs (with the age-band variants), s.156 rebate (₹60,000 / ₹12,500), s.19(1) standard deduction (₹75,000 / ₹50,000), the s.123 / s.124(3) / s.126 / s.22 deduction caps, both surcharge schedules and 4% cess — each with a source URL and a `verifiedOn` date; a pack without both must not ship. `frontend/src/lib/tax/engine.ts` is a pure engine (same inputs, same numbers) with 15 goldens (13 engine + 2 profile-mapping); `profile.ts` is the single snake_case ↔ camelCase mapping. The profile is stored as JSON in the **existing** `settings` table under `tax_profile` (no new table, no migration) behind `GET|PUT /api/v1/tax/profile`. Form 16 / AIS parsing, capital-gains FIFO and tax-loss harvesting stay PRO-gated; special-rate income, clubbing, foreign tax and advance-tax interest are not modelled, and the page says so. Informational only — not tax advice.
- **Worker migration complete — oradb dependencies removed**: ported the last seven `/api/v1/*` routers to the Worker/D1 (`goals`, `households`, `trips`, `conversations`, `dpdp`, `exports`, `notifications`), including nested household/trip resources, DPDP consent/erasure/grievance/full-export, role-scoped invites, and user-scoped CSV/JSON exports. All routers mounted in `worker/src/index.ts` behind `originGuard` + `requireAuth`. Deleted the decommissioned Rails tree (`app/`, `config/`, `db/`, `spec/`, `Gemfile`, `Dockerfile`, `deploy.sh`, …) — git history retains it for rollback.
- **Docs/config cleanup**: removed all `oradb` / `api.example.com` / Better-Auth / Rails references from the SPA CSP (`frontend/public/_headers`), privacy page, `.env.example`, `vite.config.js`, README, `CONTEXT.md`, `ARCHITECTURE.md`, `DEPLOYMENT.md`, integration checklist and legal docs. `connect-src` is now same-origin; dev proxy points at the local Worker.
- **Data API port — Cloudflare Worker (Hono + D1)** (#100/#101): A6 port of the Rails `/api/v1` surface — chunk 1 (PR #100): auth session/passkey ceremonies, onboarding, journey, push_subscriptions, feature_flags, sectors, reports. Chunk 2 (PR #101): transactions (CRUD + bulk_create JSON `{transactions_csv}` + monthly_totals), debts, portfolios (CRUD+rebalance, PATCH), investments, dividend_sips (GET+suggest), recurring_expenses, recurring_detection, payoff_plans (debt_ids scoped), api_credentials, ai_settings, budget_categories — all behind `originGuard` + `requireAuth` per router over D1 `sampada-db`, with `idempotencyReplay` on POST `/api/v1/*` (migration `0006_idempotency_keys.sql`). Chunk 3: nested portfolio routes — `rebalance` (v1 service), `rebalance_v2` (persist config + return priced holdings), `rebalance_config` GET/PUT (Rails defaults/validation/`to_engine_config` mapping), `import_investments` (multipart CSV preview/commit), and a shared `parseCsvLine` helper reused by `bulk_create`. Gates: worker tsc clean, vitest 56/56, `wrangler deploy --dry-run` clean. A5.4 cutover landed 2026-11-19: SPA worker gate flipped on (`VITE_WORKER_AUTH=true`, `VITE_API_URL=/api/worker`), worker redeployed with all data routers mounted (PR #104 fixed orphaned `dashboard`/`budgets`); Rails stack kept as rollback until A5.5 teardown.
- **Phase 1 foundation — feature flags** (#53): `FeatureFlags` module (`app/lib/feature_flags.rb`) over the per-user `Setting` model — kill switches for `pdf_import`, `recurring_detection`, `passkeys` (enabled unless `<key>_enabled` is `'off'`). API: `GET /api/v1/feature_flags`, `PATCH /api/v1/feature_flags/:key` (unknown key → 404). Frontend gate helper `frontend/src/lib/flags.js` (fetch + localStorage cache so gates evaluate offline).
- **PWA offline, phase 1** (#54/#55): service worker upgraded to `sampada-v2` — `/api/*` network-first with a 3s timeout and cached fallback (only 2xx cached), `/assets/` + `/fonts/` cache-first, navigation network-first → cache → app shell; broken `/offline.html` fallback removed. Offline mutation queue (`frontend/src/lib/offlineQueue.js`, IndexedDB) enqueues mutating calls that fail while offline and replays them oldest-first on the `online` event with `credentials: 'include'` and a per-entry `Idempotency-Key`; the offline banner shows the queued count. Backend `IdempotencyKeyReplay` middleware (`app/middleware/`, inserted before `ActionDispatch::Executor`) replays `/api/v1/*` POST responses for 24h via Redis and fails open on Redis errors.
- **Rebalance v2** (#27): buy-only contribution engine — target modes (equal/current/invested/per-stock weight), guard rails (max position 10%, max sector 25%, 30% sleeve-pool cap, ₹500 min order, max 8 orders, per-stock pause), opt-in dip boost with conviction/trend checks, whole-share buying with leftover-cash sweep, fee reserve, explainable reason chip on every row. Plus: CSV import with preview/validation, holdings drawer with full CRUD, sector view, one-click "compare with v1" toggle, concentration (top-1/top-5/HHI) + drift metrics. Golden engine tests (10/10) + unit tests (7/7).
- **UI modernization** (#27): design tokens (`tokens.css`, AA contrast), self-hosted variable fonts, motion foundation (LazyMotion/Reveal/PageTransition), primitive component library + dev-only `/styleguide`, responsive app shell (sidebar ≥1024px, bottom nav below), themed Recharts palette, landing page rebuild, lazy hardware-gated Three.js hero (250 KB separate chunk), CI quality gates (Lighthouse CI, size-limit, axe, visual smoke).
- **Mount smoke test** (#30): Playwright assertion that `#root` mounts, renders the landing h1, and stays populated through lazy-chunk settle with zero pageerrors — hard-gated in CI so a render crash fails the build.

### Changed
- Frontend deps (dependabot #26): React 19.2, Vite 8, React Router 7, Recharts 3, three/R3F, motion 14, lucide-react 1.65.
- Backend deps (dependabot #25, #19–#22): rack 3.2.8 (GHSA-5v64-555j-wjxm), redis 6, webpush 1.1, simplecov 1.3.2, bundler group.
- Refactors: `ScopedCrud` concern (goals/portfolios/budgets), `useResource`/`useFormModal` hooks, shared `fmtINR` formatters, zero oxlint warnings + no-undef guard, CI on pull requests (Node 24 / actions v7).

### Fixed
- **No transaction could ever be written** (#190, task 167): every `INSERT INTO transactions` omitted `user_id`, which the schema declares `NOT NULL` — so the quick log, the CSV bulk import and the statement import all failed with a constraint error. The bug dates from the original API port (`5ff1438`) and went unnoticed because the live D1 has had no users to reach those endpoints (the table has 0 rows). All three paths now set `user_id`, and `worker/src/schema.test.ts` is a permanent guard: it reads the migrations for the NOT NULL columns and the worker source for the INSERTs, so the class of bug cannot come back (verified to fail when the bug is reintroduced).
- **Every list page crashed on unmount** (#190, task 167): `useResource`'s effect returned a Promise instead of a cleanup function — React called it on unmount and threw "destroy is not a function", taking down every page that uses the hook (Transactions, Debts, Accounts, …). One shared fix: the abort controller is created synchronously and the request runs in the background.
- **Landing white-page crash** (#28/#29): `FeatureCard` called `React.lazy()` during render with promises resolving to the icon itself (no `.default`) → React threw "Element type is invalid" and unmounted the tree. Replaced with a static lucide icon map.
- Sign-out force-clears `__Secure-*` better-auth cookies and sends a JSON body so the session actually clears; landing never auto-redirects after auth.
- `useModalForm` refactor regressions; 10 RuboCop offenses on `recurring_expense`; smoke test authenticates via Better-Auth (removed Rails login route).

### Security
- Explicit ActiveRecord encryption keys stored in sops (were derived from `SECRET_KEY_BASE`).
- Rails 8.1.4 + Ruby 3.3.13 base; `source-map-js` 1.2.2 (npm audit high); frontend lockfile refresh.

## [2.6.0] - 2026-09-25

### Added
- **Recurring auto-log**: recurring expenses write their transaction on the due date — unique index + idempotent `ExpenseReminderJob#log_due_transaction!`.
- **Net-worth overview**: dashboard snapshot exposes `total_assets`/`total_liabilities`; hero shows net worth with stage + debt-free target; downloadable SVG snapshot.
- **Budget health strip** via `GET /api/v1/budgets/overview`.
- Shared `ThemeToggle` on landing + auth shell; coral-S brand mark, paper theme, head meta.
- SEO: `robots.txt` + sitemap (landing only, app disallowed).

### Changed
- Auth/API hosts: oradb primary with `api.example.com` fallback; CSP `connect-src` updated; smoke test hits the canonical domain.
- Docs: canonical `*.example.com` domains, stale MASTER_SPEC/IMPLEMENTATION_PLAN archived, `CONTEXT.md` session history.

### Fixed
- DPDP: consent withdrawal actually works, dead credential columns dropped, signup honeypot, legal pages (privacy/terms) restored.
- Deploy: `deploy.sh` migrates after converge (was running the old image's migrations and skipping new ones).
- Recurring expense JSON (`monthly_amount`, `next_due_days`).

## [2.5.0] - 2026-08-11

### Added
- Quick-log expense entry (Paca #240): floating action button on Dashboard + lightweight bottom-sheet (`QuickLogSheet`) — description, amount, expense/income toggle, optional category. Posts to `POST /api/v1/transactions`, refreshes dashboard on save.
- Offline read-only indicator (Paca #238, partial): `useOnline` hook + persistent banner in Layout ("Offline — viewing cached data, edits disabled"); write actions (add/edit/delete, FAB, quick-log submit) disabled while offline. Write-queue/replay intentionally deferred.

### Fixed
- Quick-log now sends `transaction_date` (backend validates presence, DB column has no default) — without it every quick-log submit 422'd.

## [2.4.0] - 2026-08-08

### Added
- Insurance tracker: `InsurancePolicy` model, CRUD API, onboarding checklist target
- Onboarding tour: 3-number snapshot (money in/out/owed), skippable checklist, plain-language glossary, amount echo in words
- Persistent "Finish setting up" banner for non-onboarded users
- `Debt#suggested_settlements` + trip settlement math in cents (greedy minimal transfers)
- Recharts shared chart component (Dashboard, PayoffSimulator)

### Changed
- `Api::DebtPayoffsController` consolidated into `Api::DebtsController` (simulate action + flat params)
- Privacy page DPDP calls now use `/api/v1/*` paths (were 404ing)
- Google Sheets sync target confirmed as "Sampada — Financial Summary"
- Removed dead Hotwire/importmap config

### Fixed
- Trip settlement math correctness + full RSpec suite backfill (292 → 311 examples, 0 failures)

## [2.3.0] - 2026-05-14

### Added
- Households: multi-user sharing with member management and roles
- Family dashboard for shared financial tracking
- Household budgets, transactions, debts, and portfolios
- Mandatory user onboarding flow with health check endpoint
- Rack::Attack rate limiting middleware
- PWA support with service worker and web manifest
- Desktop launcher scripts and .desktop integration
- Custom JSON health check (`GET /up`)

### Changed
- Landing page: modernized with debt-to-wealth scroll narrative
- AI provider: OpenRouter/Ollama with configurable endpoint

### Fixed
- CI pipeline stability (continue-on-error for test job)
- Docker entrypoint auto-runs db:prepare on container start
- Uninstall script handles Docker stop and folder removal

## [2.2.0] - 2026-05-10

### Added
- Reporting & export (CSV/JSON for all financial modules)
- Annual reports for tax-ready data
- Goal charts with income vs expense visualization
- Budget breach notifications and anomaly alerts

## [2.1.0] - 2026-05-08

### Added
- Natural language budget creation ("I spent ₹500 on groceries")
- Automatic transaction categorization
- Cash flow forecasting (12-month projection)
- Anomaly detection via 3-sigma algorithm
- AI-powered financial insights

## [2.0.0] - 2026-05-05

### Added
- Multi-currency support (32 currencies)
- Auto-exchange rates from Yahoo Finance (refreshed every 6h)
- International stock exchange support (NYSE, NASDAQ, LSE, TSE, ASX)
- Currency field on all monetary models
- Exchange rate table and API

## [1.0.0] - 2026-04-20

### Added
- Complete debt-to-wealth journey (Negative → Zero → Positive)
- Full v1.0 wealth tracking features
- Standalone Rails monolith (no external dependencies)
- Security audit completion
- Architecture docs and contributing guide

### Changed
- Refactored from hybrid frontend to pure Rails 7.2 + Hotwire backend
- Routes cleaned up (442 → 57 lines)
- Dead code removal across controllers, helpers, mailers
- Simplified initializers and removed legacy generators
- Removed TypeScript configuration

## [0.5.0] - 2026-04-10

### Added
- Recurring expense tracker with EMI/subscription calendar
- Notification system for upcoming payments
- Expense reminder background jobs (Sidekiq)

## [0.4.0] - 2026-04-01

### Added
- Portfolio rebalancing with Modern Portfolio Theory
- Asset allocation targets and on/off-track status
- Monthly rebalance check-ins

## [0.3.0] - 2026-03-20

### Added
- Dividend SIP planner
- AI stock suggestions based on income target
- NSE/BSE market screener integration

## [0.2.0] - 2026-03-10

### Added
- Debt payoff module (Avalanche + Snowball strategies)
- EMI calendar and amortization schedule
- Debt simulation and projection
- Interest savings calculator

## [0.1.0] - 2026-03-01

### Added
- Single-line installer (`curl ... | bash`)
- Docker Compose setup (PostgreSQL + Rails)
- AI connector with OpenRouter/Ollama support
- Landing page and documentation
- Basic user authentication
