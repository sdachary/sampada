// Cash accounts — the balance arithmetic and the request validations.
//
// The balance query is run against a REAL SQLite (node:sqlite), not a mock:
// the thing under test is the SQL — the CASE that makes an expense subtract
// and the second branch that makes a transfer in arrive — and a mock would
// only test the mock.

import { describe, expect, it } from 'vitest';
import { DatabaseSync } from 'node:sqlite';
import { BALANCE_SQL } from '../accounts';
import { validateAccount, validateTransfer } from './accounts';

const SCHEMA = `
CREATE TABLE accounts (
  id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL,
  name TEXT NOT NULL,
  account_type TEXT NOT NULL DEFAULT 'bank',
  currency_code TEXT NOT NULL DEFAULT 'INR',
  opening_balance NUMERIC(19,4) NOT NULL DEFAULT 0,
  archived_at TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE TABLE transactions (
  id TEXT PRIMARY KEY,
  amount NUMERIC(19,4) NOT NULL,
  transaction_type TEXT DEFAULT 'expense',
  transaction_date TEXT NOT NULL,
  currency_code TEXT NOT NULL DEFAULT 'INR',
  description TEXT NOT NULL,
  account_id TEXT REFERENCES accounts(id),
  transfer_account_id TEXT REFERENCES accounts(id),
  user_id TEXT NOT NULL
);`;

type Row = Record<string, unknown>;

function seed(): DatabaseSync {
  const db = new DatabaseSync(':memory:');
  db.exec(SCHEMA);
  const addAccount = db.prepare(
    'INSERT INTO accounts (id, user_id, name, account_type, currency_code, opening_balance, archived_at, created_at, updated_at)'
    + ' VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)',
  );
  addAccount.run('a1', 'u1', 'Cash', 'cash', 'INR', 1000, null, '2026-01-01', '2026-01-01');
  addAccount.run('a2', 'u1', 'Bank', 'bank', 'INR', 5000, null, '2026-01-02', '2026-01-02');
  addAccount.run('a3', 'u1', 'Closed', 'bank', 'INR', 100, '2026-02-01', '2026-01-03', '2026-02-01');
  addAccount.run('b1', 'u2', 'Someone else', 'bank', 'INR', 999999, null, '2026-01-01', '2026-01-01');

  const addTxn = db.prepare(
    'INSERT INTO transactions (id, amount, transaction_type, transaction_date, currency_code, description, account_id, transfer_account_id, user_id)'
    + ' VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)',
  );
  addTxn.run('t1', 500, 'income', '2026-01-05', 'INR', 'Salary', 'a1', null, 'u1');
  addTxn.run('t2', 200, 'expense', '2026-01-06', 'INR', 'Groceries', 'a1', null, 'u1');
  addTxn.run('t3', 1000, 'transfer', '2026-01-07', 'INR', 'To bank', 'a1', 'a2', 'u1');
  addTxn.run('t4', 50, 'expense', '2026-01-08', 'INR', 'No account', null, null, 'u1');
  addTxn.run('t5', 100, 'transfer', '2026-01-09', 'INR', 'From bank', 'a2', 'a1', 'u1');
  addTxn.run('t6', 999, 'income', '2026-01-10', 'INR', 'No account', null, null, 'u1');
  addTxn.run('t7', 777, 'income', '2026-01-11', 'INR', 'On a closed account', 'a3', null, 'u1');
  addTxn.run('t8', 4242, 'income', '2026-01-12', 'INR', 'Another user', 'b1', null, 'u2');
  return db;
}

function balances(db: DatabaseSync, userId: string): Map<string, number> {
  const rows = db.prepare(BALANCE_SQL).all(userId, userId, userId) as Row[];
  return new Map(rows.map((r) => [String(r.id), Number(r.balance)]));
}

describe('the derived balance', () => {
  it('is the opening balance plus income, minus expenses and transfers out, plus transfers in', () => {
    const db = seed();
    const b = balances(db, 'u1');
    // a1 = 1000 + 500 (income) - 200 (expense) - 1000 (t3, out to a2) + 100 (t5, in from a2)
    expect(b.get('a1')).toBe(400);
    // a2 = 5000 + 1000 (t3, in from a1) - 100 (t5, out to a1)
    expect(b.get('a2')).toBe(5900);
    db.close();
  });

  it('leaves a transaction that belongs to no account out of every balance', () => {
    const db = seed();
    const b = balances(db, 'u1');
    // t4 (expense 50) and t6 (income 999) have no account: neither a1 nor a2
    // moved by them.
    expect(b.get('a1')).toBe(400);
    expect(b.get('a2')).toBe(5900);
    db.close();
  });

  it('drops an archived account from the list', () => {
    const db = seed();
    const b = balances(db, 'u1');
    expect(b.has('a3')).toBe(false);
    db.close();
  });

  it('never shows another user\'s accounts', () => {
    const db = seed();
    expect(balances(db, 'u1').has('b1')).toBe(false);
    // b1 = 999999 + 4242 (t8, an income of the other user)
    expect(balances(db, 'u2').get('b1')).toBe(1004241);
    db.close();
  });

  it('counts a transfer with no destination as money leaving the source only', () => {
    const db = seed();
    db.prepare(
      'INSERT INTO transactions (id, amount, transaction_type, transaction_date, currency_code, description, account_id, transfer_account_id, user_id)'
      + ' VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)',
    ).run('t9', 300, 'transfer', '2026-01-13', 'INR', 'Nowhere', 'a1', null, 'u1');
    expect(balances(db, 'u1').get('a1')).toBe(100);
    db.close();
  });

  it('leaves an account with no movements at its opening balance', () => {
    const db = seed();
    db.prepare(
      'INSERT INTO accounts (id, user_id, name, account_type, currency_code, opening_balance, archived_at, created_at, updated_at)'
      + ' VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)',
    ).run('a4', 'u1', 'Empty', 'bank', 'INR', 42, null, '2026-01-04', '2026-01-04');
    expect(balances(db, 'u1').get('a4')).toBe(42);
    db.close();
  });
});

describe('validateAccount', () => {
  it('accepts a well-formed account', () => {
    const { account, errors } = validateAccount({ name: 'Savings', account_type: 'bank', currency_code: 'INR', opening_balance: 100 });
    expect(errors).toEqual([]);
    expect(account).toEqual({ name: 'Savings', account_type: 'bank', currency_code: 'INR', opening_balance: 100 });
  });

  it('defaults the type, the currency and the opening balance', () => {
    const { account, errors } = validateAccount({ name: 'Wallet' });
    expect(errors).toEqual([]);
    expect(account).toMatchObject({ account_type: 'bank', currency_code: 'INR', opening_balance: 0 });
  });

  it('rejects a blank name, an unknown type and an unknown currency', () => {
    expect(validateAccount({ name: '  ' }).errors).toContain("Name can't be blank");
    expect(validateAccount({ name: 'x', account_type: 'card' }).errors)
      .toContain('Account type is not included in the list');
    expect(validateAccount({ name: 'x', currency_code: 'XYZ' }).errors)
      .toContain('Currency code is not included in the list');
  });

  it('rejects a negative opening balance and a non-number one', () => {
    expect(validateAccount({ name: 'x', opening_balance: -1 }).errors)
      .toContain('Opening balance must be greater than or equal to 0');
    expect(validateAccount({ name: 'x', opening_balance: 'abc' }).errors)
      .toContain('Opening balance must be a number');
  });

  it('does not accept a credit card as an account type', () => {
    // A card is a liability — sampada models those in the debts table.
    expect(validateAccount({ name: 'HDFC card', account_type: 'card' }).errors)
      .toContain('Account type is not included in the list');
  });
});

describe('validateTransfer', () => {
  it('accepts a well-formed transfer and defaults the date', () => {
    const { transfer, errors } = validateTransfer({ destination_account_id: 'a2', amount: 500 });
    expect(errors).toEqual([]);
    expect(transfer).toMatchObject({ destination_account_id: 'a2', amount: 500 });
    expect(transfer!.transaction_date).toMatch(/^\d{4}-\d{2}-\d{2}$/);
  });

  it('rejects a missing destination, a zero or negative amount and a broken date', () => {
    expect(validateTransfer({ amount: 10 }).errors).toContain("Destination account can't be blank");
    expect(validateTransfer({ destination_account_id: 'a2', amount: 0 }).errors)
      .toContain('Amount must be greater than 0');
    expect(validateTransfer({ destination_account_id: 'a2', amount: -5 }).errors)
      .toContain('Amount must be greater than 0');
    expect(validateTransfer({ destination_account_id: 'a2', amount: 5, transaction_date: 'not-a-date' }).errors)
      .toContain('Transaction date is not a valid date');
  });
});
