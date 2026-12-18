// The Rust ports, loaded before the units they serve: the tool's block in
// each unit rebinds the TypeScript functions to the native ones, and it
// finds them on `globalThis.__rustAnything`. This import has to come first —
// ES module imports are evaluated in the order they are written.
import './rust/workers';
import { Hono } from 'hono';
import type { SafeUser } from './session';
import { HALF_HOUR_CRON, DAILY_CRON, handleScheduled } from './jobs/dispatch';
import { drainDue } from './jobs/queue';
import privacyHtml from './legal/privacy.html';
import termsHtml from './legal/terms.html';
import { idempotencyReplay } from './api/idempotency';
import { dashboard } from './api/dashboard';
import { probe } from './api/probe';
import budgets from './api/budgets';
import onboarding from './api/onboarding';
import journey from './api/journey';
import push from './api/push';
import featureFlags from './api/featureFlags';
import sectors from './api/sectors';
import reports from './api/reports';
import transactions from './api/transactions';
import accounts from './api/accounts';
import debts from './api/debts';
import payoffPlans from './api/payoff_plans';
import insurancePolicies from './api/insurance_policies';
import portfolios from './api/portfolios';
import investments from './api/investments';
import dividendSips from './api/dividend_sips';
import recurringExpenses from './api/recurring_expenses';
import recurringDetection from './api/recurring_detection';
import apiCredentials from './api/api_credentials';
import aiSettings from './api/ai_settings';
import budgetCategories from './api/budget_categories';
import categorizationRules from './api/categorization_rules';
import clientErrors from './api/client_errors';
import statementImports from './api/statement_imports';
import goals from './api/goals';
import exports from './api/exports';
import notifications from './api/notifications';
import households from './api/households';
import trips from './api/trips';
import conversations from './api/conversations';
import dpdp from './api/dpdp';
import tax from './api/tax';
import { backfill, search } from './api/search';

export type Bindings = {
  DB: D1Database;
  ENVIRONMENT: string;
  RP_ID: string;
  RP_NAME: string;
  ALLOWED_ORIGINS: string;
  FILES?: R2Bucket;
  RESEND_API_KEY?: string;
  EMAIL_FROM?: string;
  TURNSTILE_SECRET_KEY?: string;
  D1_PROBE_TOKEN?: string;
  VAPID_PUBLIC_KEY?: string;
  VAPID_PRIVATE_KEY?: string;
  VAPID_SUBJECT?: string;
  DATABASE_BACKUP_ENABLED?: string;
  // task 316: tunnel-first embed with Workers AI fallback (both free tier).
  AI?: { run: (model: string, inputs: unknown) => Promise<unknown> };
  EMBED_TUNNEL_URL?: string;
  EMBED_CLIENT_ID?: string;
  EMBED_CLIENT_SECRET?: string;
  EMBED_BACKFILL_TOKEN?: string;
};

export type AppEnv = {
  Bindings: Bindings;
  Variables: { user: SafeUser };
};

export const app = new Hono<AppEnv>();

app.get('/up', (c) => {
  // Which Rust ports this isolate is running. The wasm loads once per isolate;
  // if it did not load, the units fall back to TypeScript — silently, because
  // a Worker that throws at import time is worse than one that answers. So the
  // health endpoint says which one is live, and a curl can prove it.
  const rust = globalThis.__rustAnything;
  const loaded = (['otp', 'session', 'crypto'] as const).filter((unit) => rust?.[unit]);
  return c.json({ status: 'ok', service: 'sampada-api', rust: loaded });
});

// The auth routes are not here: they live in the native Rust worker
// (`sampada-api-rust`), routed at `sampada.example.com/api/v1/auth/*`. This
// worker reads the session cookie that worker issues.
// Idempotency-Key replay — only POST /api/v1/* routes. The method check inside
// the middleware keeps every GET out of the conflict path.
app.use('/api/v1/*', idempotencyReplay);
// Data routers — requireAuth + originGuard live inside each router (a global
// /api/v1/* gate would also cover the unauthenticated endpoints).
app.route('/api/v1/probe', probe);
app.route('/api/v1/dashboard', dashboard);
app.route('/api/v1/budgets', budgets);
app.route('/api/v1/onboarding', onboarding);
app.route('/api/v1/journey', journey);
app.route('/api/v1/push_subscriptions', push);
app.route('/api/v1/feature_flags', featureFlags);
app.route('/api/v1/sectors', sectors);
app.route('/api/v1/reports', reports);
// Register search BEFORE the transactions router: its `/:id` would otherwise
// match `/transactions/search` as a transaction id and return 404.
app.route('/api/v1/transactions/search', search);
app.route('/api/transactions/search', search);
app.route('/api/v1/transactions/embeddings/backfill', backfill);
app.route('/api/v1/transactions', transactions);
app.route('/api/v1/accounts', accounts);
app.route('/api/v1/debts', debts);
app.route('/api/v1/payoff_plans', payoffPlans);
app.route('/api/v1/insurance_policies', insurancePolicies);
app.route('/api/v1/portfolios', portfolios);
app.route('/api/v1/investments', investments);
app.route('/api/v1/dividend_sips', dividendSips);
app.route('/api/v1/recurring_expenses', recurringExpenses);
app.route('/api/v1/recurring_detection', recurringDetection);
app.route('/api/v1/api_credentials', apiCredentials);
app.route('/api/v1/ai_settings', aiSettings);
app.route('/api/v1/budget_categories', budgetCategories);
app.route('/api/v1/categorization_rules', categorizationRules);
app.route('/api/v1/client_errors', clientErrors);
app.route('/api/v1/statement_imports', statementImports);
app.route('/api/v1/goals', goals);
app.route('/api/v1/exports', exports);
app.route('/api/v1/notifications', notifications);
app.route('/api/v1/households', households);
app.route('/api/v1/trips', trips);
app.route('/api/v1/conversations', conversations);
app.route('/api/v1/dpdp', dpdp);
app.route('/api/v1/tax', tax);

// DPDP legal pages: self-rendering, CONFIG-driven HTML imported as text modules.
app.get('/privacy', (c) => c.html(privacyHtml));
app.get('/terms', (c) => c.html(termsHtml));

app.notFound(() => {
  return Response.json({ error: 'not found' }, { status: 404 });
});

const worker = {
  fetch: app.fetch,
  scheduled: async (event: ScheduledEvent, env: Bindings, ctx: ExecutionContext): Promise<void> => {
    ctx.waitUntil(
      (async () => {
        await handleScheduled(event.cron, env);
        await drainDue(env);
      })(),
    );
  },
};

export default worker;
