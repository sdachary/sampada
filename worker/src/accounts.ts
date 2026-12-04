// Cash accounts — the rules shared by the API controller and the nightly
// net-worth snapshot.
//
// The balance is never stored: it is derived from the ledger, so it cannot
// drift from the transactions. A transaction touches an account through
// `transactions.account_id` (money out) and `transactions.transfer_account_id`
// (money in); a transfer is one row carrying both.
//
// No imports on purpose: this module is used by the API layer *and* the jobs,
// so it must not depend on either.

/** A credit card is a liability and sampada models liabilities in the
 *  `debts` table — so a card is not an account here. */
export const ACCOUNT_TYPES = ['bank', 'cash', 'wallet'] as const;

export type AccountType = (typeof ACCOUNT_TYPES)[number];

/** Every account of one user with its derived balance.
 *
 *    balance = opening_balance
 *            + income tagged to the account
 *            - expenses tagged to the account
 *            - transfers out of the account
 *            + transfers into the account
 *
 *  One pass over the transactions, two grouped branches: money leaving an
 *  account (`account_id`) and money arriving in one (`transfer_account_id`).
 *  Exported so the test runs the exact SQL the worker runs. */
export const BALANCE_SQL = `
WITH movements AS (
  SELECT account_id AS id,
         SUM(CASE transaction_type
               WHEN 'income' THEN amount
               WHEN 'expense' THEN -amount
               WHEN 'transfer' THEN -amount
               ELSE 0 END) AS delta
    FROM transactions
   WHERE user_id = ? AND account_id IS NOT NULL
   GROUP BY account_id
  UNION ALL
  SELECT transfer_account_id AS id, SUM(amount) AS delta
    FROM transactions
   WHERE user_id = ? AND transfer_account_id IS NOT NULL AND transaction_type = 'transfer'
   GROUP BY transfer_account_id
)
SELECT a.id, a.name, a.account_type, a.currency_code, a.opening_balance,
       a.archived_at, a.created_at, a.updated_at,
       a.opening_balance + COALESCE(SUM(m.delta), 0) AS balance
  FROM accounts a
  LEFT JOIN movements m ON m.id = a.id
 WHERE a.user_id = ? AND a.archived_at IS NULL
 GROUP BY a.id
 ORDER BY a.created_at`;
