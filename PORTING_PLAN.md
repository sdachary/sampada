# KAN-346: Port Remaining Hono Endpoints to Rust Worker

## Remaining Hono-only Routes to Port

Based on comparison of `worker/src/index.ts` (Hono) vs `worker/rust/sampada-worker-rs/src/routes.rs` (Rust):

### Missing Route Modules (13)

| Route | Hono Path | Status | Priority |
|-------|-----------|--------|----------|
| Route | Hono Path | Status | Priority |
|-------|-----------|--------|----------|
| `feature_flags` | `/api/v1/feature_flags` | ✅ Done | High |
| `sectors` | `/api/v1/sectors` | ✅ Done | High |
| `reports` | `/api/v1/reports` | ❌ Missing | High |
| `transactions/search` | `/api/v1/transactions/search` | ❌ Missing | High |
| `transactions/embeddings/backfill` | `/api/v1/transactions/embeddings/backfill` | ❌ Missing | Medium |
| `budget_categories` | `/api/v1/budget_categories` | ❌ Missing | Medium |
| `categorization_rules` | `/api/v1/categorization_rules` | ❌ Missing | Medium |
| `client_errors` | `/api/v1/client_errors` | ❌ Missing | Medium |
| `notifications` | `/api/v1/notifications` | ❌ Missing | Medium |
| `tax` | `/api/v1/tax` | ❌ Missing | Medium |
| `search` | `/api/v1/search` | ❌ Missing | Low |
| `backfill` | `/api/v1/transactions/embeddings/backfill` | ❌ Missing | Low |
| `push_subscriptions` | `/api/v1/push_subscriptions` | ✅ Rust has `push.rs` | Verify parity |

### Routes with Parity (Already in Rust)

| Hono Route | Rust Module |
|------------|-------------|
| `/api/v1/probe` | `probe.rs` (as `/api/v1/probe/d1`) |
| `/api/v1/dashboard` | `dashboard.rs` |
| `/api/v1/budgets` | `budgets.rs` |
| `/api/v1/onboarding` | `onboarding.rs` |
| `/api/v1/push_subscriptions` | `push.rs` |
| `/api/v1/feature_flags` | ❌ Missing |
| `/api/v1/sectors` | ❌ Missing |
| `/api/v1/reports` | ❌ Missing |
| `/api/v1/transactions` | `transactions.rs` |
| `/api/v1/accounts` | `accounts.rs` |
| `/api/v1/debts` | `debts.rs` |
| `/api/v1/payoff_plans` | `payoff_plans.rs` |
| `/api/v1/insurance_policies` | `insurance_policies.rs` |
| `/api/v1/portfolios` | `portfolios.rs` |
| `/api/v1/investments` | `investments.rs` |
| `/api/v1/dividend_sips` | `dividend_sips.rs` |
| `/api/v1/recurring_expenses` | `recurring_expenses.rs` |
| `/api/v1/recurring_detection` | `recurring_detection.rs` |
| `/api/v1/api_credentials` | `api_credentials.rs` |
| `/api/v1/ai_settings` | `ai_settings.rs` |
| `/api/v1/budget_categories` | ❌ Missing |
| `/api/v1/categorization_rules` | ❌ Missing |
| `/api/v1/client_errors` | ❌ Missing |
| `/api/v1/statement_imports` | `statement_imports.rs` |
| `/api/v1/goals` | `goals.rs` |
| `/api/v1/exports` | `exports.rs` |
| `/api/v1/notifications` | ❌ Missing |
| `/api/v1/households` | `households.rs` |
| `/api/v1/trips` | `trips.rs` |
| `/api/v1/conversations` | `conversations.rs` |
| `/api/v1/dpdp` | `dpdp.rs` |
| `/api/v1/tax` | ❌ Missing |
| `/api/v1/transactions/search` | ❌ Missing |
| `/api/v1/transactions/embeddings/backfill` | ❌ Missing |
| `/api/v1/search` | ❌ Missing |
| `/api/v1/backfill` | ❌ Missing |
| `/api/v1/conversations` | `conversations.rs` |
| `/api/v1/dpdp` | `dpdp.rs` |
| `/api/v1/tax` | ❌ Missing |

## Porting Strategy

1. **Phase 1: High-priority core routes** (feature_flags, sectors, reports)
2. **Phase 2: Transaction-related** (search, embeddings/backfill, budget_categories, categorization_rules, client_errors)
3. **Phase 3: Supporting features** (notifications, tax, search, backfill)
4. **Phase 4: Cutover & decommission**

## Implementation Notes

- Each route module follows the pattern in `routes.rs` with `route!` macro
- Use existing patterns from similar routes (e.g., `transactions.rs` for search)
- Add tests in `tests/` directory
- Follow existing patterns for auth, validation, error handling
- Use `executor.hybrid_run` for any opencode integration

## Cutover Plan

1. Port all missing routes
2. Run full test suite
3. Deploy Rust worker with all routes
4. Update DNS/routing to point to Rust worker
5. Monitor for 48 hours
6. Decommission Hono worker (`sampada-api-production`)

## References

- Hono routes: `worker/src/index.ts`
- Rust routes: `worker/rust/sampada-worker-rs/src/routes.rs`
- Hono route implementations: `worker/src/api/*.ts`
- Rust route implementations: `worker/rust/sampada-worker-rs/src/routes/*.rs`
