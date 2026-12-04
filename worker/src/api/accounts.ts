// Api::AccountsController — cash accounts with derived balances, and the
// transfers that move money between them.
//
// The balance is never stored: BALANCE_SQL derives it from the ledger, so it
// cannot drift from the transactions. A transfer is ONE transaction row
// carrying both account columns (account_id = money out, transfer_account_id =
// money in), which is why a transfer leaves the income/expense reports
// untouched and why total cash does not change when money moves.
//
// A credit card is not an account here — it is a liability, and sampada models
// liabilities in the debts table.

import { Hono } from 'hono';
import type { AppEnv } from '../index';
import { originGuard, requireAuth } from '../auth';
import { ACCOUNT_TYPES, BALANCE_SQL, type AccountType } from '../accounts';
import {
  CURRENCY_CODES, castDecimal, error, jsonBody, nowIso, num, round2, success, symbolFor, todayIso,
} from './util';

const router = new Hono<AppEnv>();
router.use('*', originGuard, requireAuth);

type AccountRow = {
  id: string; name: string; account_type: string; currency_code: string;
  opening_balance: number; archived_at: string | null; created_at: string; updated_at: string;
  balance?: number;
};

export type AccountInput = {
  name: string;
  account_type: AccountType;
  currency_code: string;
  opening_balance: number;
};

function accountJson(row: AccountRow) {
  const cc = row.currency_code || 'INR';
  return {
    id: row.id,
    name: row.name,
    account_type: row.account_type,
    currency_code: cc,
    currency_symbol: symbolFor(cc),
    opening_balance: round2(num(row.opening_balance)),
    balance: round2(num(row.balance)),
    archived_at: row.archived_at,
    created_at: row.created_at,
  };
}

/** Account model validations, in definition order:
 *  presence(name) → inclusion(account_type) → inclusion(currency_code) →
 *  numericality(opening_balance, >= 0). */
export function validateAccount(input: Record<string, unknown>): {
  account: AccountInput | null; errors: string[];
} {
  const errs: string[] = [];
  const name = input.name == null ? '' : String(input.name).trim();
  if (name === '') errs.push("Name can't be blank");
  else if (name.length > 80) errs.push('Name is too long (maximum 80 characters)');

  const accountType = input.account_type === undefined || input.account_type === null
    ? 'bank' : String(input.account_type);
  if (!ACCOUNT_TYPES.includes(accountType as AccountType)) {
    errs.push('Account type is not included in the list');
  }

  const currency = input.currency_code === undefined || input.currency_code === null
    ? 'INR' : String(input.currency_code);
  if (!CURRENCY_CODES.includes(currency)) {
    errs.push('Currency code is not included in the list');
  }

  const opening = input.opening_balance === undefined || input.opening_balance === null
    ? 0 : castDecimal(input.opening_balance);
  if (opening === null) errs.push('Opening balance must be a number');
  else if (opening < 0) errs.push('Opening balance must be greater than or equal to 0');

  if (errs.length) return { account: null, errors: errs };
  return {
    account: {
      name,
      account_type: accountType as AccountType,
      currency_code: currency,
      opening_balance: opening as number,
    },
    errors: [],
  };
}

/** Transfer model validations. The source and the destination are resolved by
 *  the caller (they must exist and belong to the user); this checks the
 *  request itself: a different destination, a positive amount, and a date. */
export function validateTransfer(input: Record<string, unknown>): {
  transfer: { destination_account_id: string; amount: number; description: string; transaction_date: string } | null;
  errors: string[];
} {
  const errs: string[] = [];
  const destinationId = input.destination_account_id == null ? '' : String(input.destination_account_id).trim();
  if (destinationId === '') errs.push("Destination account can't be blank");

  const amount = castDecimal(input.amount);
  if (amount === null) errs.push("Amount can't be blank");
  else if (amount <= 0) errs.push('Amount must be greater than 0');

  const date = input.transaction_date == null || String(input.transaction_date).trim() === ''
    ? todayIso() : String(input.transaction_date).trim();
  if (Number.isNaN(Date.parse(date))) errs.push('Transaction date is not a valid date');

  if (errs.length) return { transfer: null, errors: errs };
  return {
    transfer: {
      destination_account_id: destinationId,
      amount: amount as number,
      description: input.description == null || String(input.description).trim() === ''
        ? '' : String(input.description).trim(),
      transaction_date: date,
    },
    errors: [],
  };
}

// GET /api/v1/accounts — the list, each with its derived balance.
router.get('/', async (c) => {
  const user = c.get('user');
  const rows = await c.env.DB.prepare(BALANCE_SQL)
    .bind(user.id, user.id, user.id)
    .all<AccountRow>();
  return success(c, rows.results.map(accountJson));
});

// POST /api/v1/accounts — create.
router.post('/', async (c) => {
  const user = c.get('user');
  const body = await jsonBody<Record<string, unknown>>(c);
  const { account, errors } = validateAccount(body);
  if (errors.length) return error(c, 'Validation failed', 422, errors);

  const now = nowIso();
  const id = crypto.randomUUID();
  await c.env.DB.prepare(
    `INSERT INTO accounts (id, user_id, name, account_type, currency_code, opening_balance, created_at, updated_at)
     VALUES (?, ?, ?, ?, ?, ?, ?, ?)`,
  ).bind(
    id, user.id, account!.name, account!.account_type, account!.currency_code,
    account!.opening_balance, now, now,
  ).run();

  const row = await c.env.DB.prepare('SELECT * FROM accounts WHERE id = ?').bind(id).first<AccountRow>();
  // A new account has no movements yet, so its balance is its opening balance.
  return c.json(accountJson({ ...row!, balance: account!.opening_balance }), 201);
});

// PATCH /api/v1/accounts/:id — rename / re-type / re-base.
router.patch('/:id', async (c) => {
  const user = c.get('user');
  const id = c.req.param('id');
  const existing = await c.env.DB.prepare('SELECT * FROM accounts WHERE id = ? AND user_id = ?')
    .bind(id, user.id).first<AccountRow>();
  if (!existing) return error(c, 'Record not found', 404);

  const body = await jsonBody<Record<string, unknown>>(c);
  const merged = {
    name: body.name === undefined ? existing.name : body.name,
    account_type: body.account_type === undefined ? existing.account_type : body.account_type,
    currency_code: body.currency_code === undefined ? existing.currency_code : body.currency_code,
    opening_balance: body.opening_balance === undefined ? existing.opening_balance : body.opening_balance,
  };
  const { account, errors } = validateAccount(merged);
  if (errors.length) return error(c, 'Validation failed', 422, errors);

  await c.env.DB.prepare(
    `UPDATE accounts SET name = ?, account_type = ?, currency_code = ?, opening_balance = ?, updated_at = ?
     WHERE id = ? AND user_id = ?`,
  ).bind(
    account!.name, account!.account_type, account!.currency_code, account!.opening_balance, nowIso(), id, user.id,
  ).run();

  const rows = await c.env.DB.prepare(BALANCE_SQL).bind(user.id, user.id, user.id).all<AccountRow>();
  const row = rows.results.find((r) => r.id === id);
  return success(c, accountJson(row ?? { ...existing, ...account! }));
});

// DELETE /api/v1/accounts/:id — archive. The rows are kept so the transactions
// that referenced the account keep their history; an archived account leaves
// the balances and the net worth.
router.delete('/:id', async (c) => {
  const user = c.get('user');
  const id = c.req.param('id');
  const existing = await c.env.DB.prepare('SELECT * FROM accounts WHERE id = ? AND user_id = ?')
    .bind(id, user.id).first<AccountRow>();
  if (!existing) return error(c, 'Record not found', 404);
  if (existing.archived_at) return success(c, accountJson(existing));

  // The balance it had before it was archived — the money is still there, the
  // account is just closed.
  const rows = await c.env.DB.prepare(BALANCE_SQL).bind(user.id, user.id, user.id).all<AccountRow>();
  const current = rows.results.find((r) => r.id === id) ?? existing;

  const archivedAt = nowIso();
  await c.env.DB.prepare('UPDATE accounts SET archived_at = ?, updated_at = ? WHERE id = ? AND user_id = ?')
    .bind(archivedAt, archivedAt, id, user.id).run();
  return success(c, accountJson({ ...current, archived_at: archivedAt }));
});

// POST /api/v1/accounts/:id/transfer — move money from this account to
// another. One transaction row with both account columns.
router.post('/:id/transfer', async (c) => {
  const user = c.get('user');
  const sourceId = c.req.param('id');
  const source = await c.env.DB.prepare(
    'SELECT * FROM accounts WHERE id = ? AND user_id = ? AND archived_at IS NULL',
  ).bind(sourceId, user.id).first<AccountRow>();
  if (!source) return error(c, 'Record not found', 404);

  const body = await jsonBody<Record<string, unknown>>(c);
  const { transfer, errors } = validateTransfer(body);
  if (errors.length) return error(c, 'Validation failed', 422, errors);

  if (transfer!.destination_account_id === sourceId) {
    return error(c, 'Validation failed', 422, ['Source and destination must be different accounts']);
  }
  const destination = await c.env.DB.prepare(
    'SELECT * FROM accounts WHERE id = ? AND user_id = ? AND archived_at IS NULL',
  ).bind(transfer!.destination_account_id, user.id).first<AccountRow>();
  if (!destination) return error(c, 'Record not found', 404);
  if (source.currency_code !== destination.currency_code) {
    return error(c, 'Validation failed', 422, ['Accounts must have the same currency']);
  }

  const now = nowIso();
  const id = crypto.randomUUID();
  const description = transfer!.description || `Transfer to ${destination.name}`;
  await c.env.DB.prepare(
    `INSERT INTO transactions (id, description, amount, transaction_type, transaction_date,
       currency_code, account_id, transfer_account_id, user_id, created_at, updated_at)
     VALUES (?, ?, ?, 'transfer', ?, ?, ?, ?, ?, ?, ?)`,
  ).bind(
    id, description, transfer!.amount, transfer!.transaction_date, source.currency_code,
    sourceId, destination.id, user.id, now, now,
  ).run();

  const rows = await c.env.DB.prepare(BALANCE_SQL).bind(user.id, user.id, user.id).all<AccountRow>();
  return c.json({
    transaction: { id, description, amount: round2(transfer!.amount), transaction_type: 'transfer', transaction_date: transfer!.transaction_date, currency_code: source.currency_code, account_id: sourceId, transfer_account_id: destination.id },
    source: accountJson(rows.results.find((r) => r.id === sourceId) ?? source),
    destination: accountJson(rows.results.find((r) => r.id === destination.id) ?? destination),
  }, 201);
});

export default router;
