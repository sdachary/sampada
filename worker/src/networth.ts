// Net worth — ONE implementation of the snapshot, shared by the nightly job
// (jobs/maintenance.ts) and the inline snapshot the journey page creates
// (api/util.ts).
//
// Two copies of this drifted before: the job wrote
// `{ portfolios, debt_count }` and the inline one wrote
// `{ debts, portfolios, base_currency }` — and a cash leg would have landed
// in only one of them. One snapshot per user per day, whichever path asks.

import type { Bindings } from './index';
import { BALANCE_SQL } from './accounts';
import { convertAmount } from './jobs/data';

export type SnapshotBreakdown = {
  debts: number;
  portfolios: Array<{ portfolio_id: string; value: number; currency: string }>;
  accounts: Array<{ account_id: string; value: number; currency: string }>;
  base_currency: string;
};

/** Write today's net-worth snapshot for one user.
 *  Returns false when the day already has one — the caller decides what to
 *  do then (the job skips, the inline path returns the existing row). */
export async function writeSnapshot(
  env: Bindings, userId: string, currency: string, today: string, nowIso: string,
): Promise<boolean> {
  const existing = await env.DB.prepare('SELECT id FROM net_worth_snapshots WHERE user_id = ? AND snapshot_date = ?')
    .bind(userId, today)
    .first<{ id: string }>();
  if (existing) return false;

  const debts = await env.DB.prepare(
    "SELECT amount, paid_amount, currency_code FROM debts WHERE user_id = ? AND status = 'active'",
  )
    .bind(userId)
    .all<{ amount: number; paid_amount: number; currency_code: string }>();
  let totalLiabilities = 0;
  for (const debt of debts.results) {
    const remaining = Number(debt.amount) - Number(debt.paid_amount);
    totalLiabilities += await convertAmount(env, remaining, debt.currency_code, currency);
  }

  const portfolios = await env.DB.prepare('SELECT id, currency_code FROM portfolios WHERE user_id = ?')
    .bind(userId)
    .all<{ id: string; currency_code: string }>();
  let totalAssets = 0;
  const portfolioBreakdown: SnapshotBreakdown['portfolios'] = [];
  for (const portfolio of portfolios.results) {
    const holdings = await env.DB.prepare('SELECT shares, current_price FROM investments WHERE portfolio_id = ?')
      .bind(portfolio.id)
      .all<{ shares: number; current_price: number }>();
    const value = holdings.results.reduce((sum, h) => (Number(h.shares) || 0) * (Number(h.current_price) || 0), 0);
    totalAssets += await convertAmount(env, value, portfolio.currency_code, currency);
    portfolioBreakdown.push({ portfolio_id: portfolio.id, value, currency: portfolio.currency_code });
  }

  // Cash accounts — the cash leg of net worth, with the same derived balance
  // the accounts API serves (BALANCE_SQL), so the two can never disagree. An
  // archived account is already excluded by that query.
  const accountRows = await env.DB.prepare(BALANCE_SQL)
    .bind(userId, userId, userId)
    .all<{ id: string; currency_code: string; balance: number }>();
  const accountBreakdown: SnapshotBreakdown['accounts'] = [];
  for (const account of accountRows.results) {
    const value = Number(account.balance) || 0;
    totalAssets += await convertAmount(env, value, account.currency_code, currency);
    accountBreakdown.push({ account_id: account.id, value, currency: account.currency_code });
  }

  const round4 = (n: number): number => Math.round(n * 10000) / 10000;
  await env.DB.prepare(
    `INSERT INTO net_worth_snapshots (id, user_id, snapshot_date, currency_code, total_assets, total_liabilities, net_worth, breakdown, created_at, updated_at)
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
  )
    .bind(
      crypto.randomUUID(),
      userId,
      today,
      currency,
      round4(totalAssets),
      round4(totalLiabilities),
      round4(totalAssets - totalLiabilities),
      JSON.stringify({
        debts: totalLiabilities,
        portfolios: portfolioBreakdown,
        accounts: accountBreakdown,
        base_currency: currency,
      } satisfies SnapshotBreakdown),
      nowIso,
      nowIso,
    )
    .run();
  return true;
}
