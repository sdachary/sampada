-- 0012: cash accounts — user-managed accounts with derived balances.
--
-- The balance is never stored: it is derived from the ledger, so it cannot
-- drift from the transactions. A transaction touches an account through
-- account_id (money out) and transfer_account_id (money in); a transfer is
-- one row carrying both.
--
-- account_type is bank | cash | wallet — a credit card is a liability and
-- sampada models liabilities in the debts table, not here.
CREATE TABLE IF NOT EXISTS accounts (
  id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL REFERENCES users(id),
  name TEXT NOT NULL,
  account_type TEXT NOT NULL DEFAULT 'bank',
  currency_code TEXT NOT NULL DEFAULT 'INR',
  opening_balance NUMERIC(19,4) NOT NULL DEFAULT 0,
  archived_at TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS index_accounts_on_user_id ON accounts(user_id);

ALTER TABLE transactions ADD COLUMN account_id TEXT REFERENCES accounts(id);
ALTER TABLE transactions ADD COLUMN transfer_account_id TEXT REFERENCES accounts(id);

CREATE INDEX IF NOT EXISTS index_transactions_on_account_id ON transactions(account_id);
CREATE INDEX IF NOT EXISTS index_transactions_on_transfer_account_id ON transactions(transfer_account_id);
