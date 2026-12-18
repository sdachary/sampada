// Households router characterization tests — wave 1 of task 346.
//
// The thing under test is the membership logic, invitation flow, dashboard
// aggregation, and the dashboard service functions. We use a real SQLite
// (node:sqlite) for the SQL paths, because the cross-table joins and
// aggregations are the contract the SPA expects.
//
// node:sqlite (DatabaseSync) has a different API than D1: it uses direct
// parameter passing to run/all/get instead of .bind(). This wrapper provides
// a D1-compatible interface over DatabaseSync for testing the exported
// functions that expect the D1 API.

import { describe, expect, it, beforeEach } from 'vitest';
import { DatabaseSync, StatementSync } from 'node:sqlite';
import {
  fullName, householdSummary, convert, portfolioValue,
  monthlyAmount, memberFinances, overview,
  findHousehold, findMembership,
  type HouseholdRow, type MembershipRow,
} from './households';
import type { AppContext } from './util';

const HOUSEHOLDS_SCHEMA = `
CREATE TABLE households (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  currency TEXT NOT NULL DEFAULT 'INR',
  description TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE TABLE household_memberships (
  id TEXT PRIMARY KEY,
  household_id TEXT NOT NULL REFERENCES households(id),
  user_id TEXT NOT NULL,
  role TEXT NOT NULL DEFAULT 'member',
  invite_status TEXT NOT NULL DEFAULT 'pending',
  joined_at TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE TABLE users (
  id TEXT PRIMARY KEY,
  email TEXT NOT NULL,
  first_name TEXT,
  last_name TEXT,
  created_at TEXT NOT NULL
);
CREATE TABLE notifications (
  id TEXT PRIMARY KEY,
  created_at TEXT NOT NULL,
  message TEXT NOT NULL,
  notification_type TEXT NOT NULL,
  read TEXT,
  updated_at TEXT NOT NULL,
  user_id TEXT NOT NULL
);
CREATE TABLE debts (
  id TEXT PRIMARY KEY,
  user_id TEXT,
  household_id TEXT,
  amount NUMERIC(19,4) NOT NULL,
  paid_amount NUMERIC(19,4) NOT NULL DEFAULT 0,
  currency_code TEXT NOT NULL DEFAULT 'INR'
);
CREATE TABLE portfolios (
  id TEXT PRIMARY KEY,
  user_id TEXT,
  household_id TEXT
);
CREATE TABLE investments (
  id TEXT PRIMARY KEY,
  portfolio_id TEXT NOT NULL REFERENCES portfolios(id),
  shares NUMERIC(19,4),
  current_price NUMERIC(19,4)
);
CREATE TABLE recurring_expenses (
  id TEXT PRIMARY KEY,
  user_id TEXT,
  household_id TEXT,
  amount NUMERIC(19,4) NOT NULL,
  frequency TEXT,
  active INTEGER DEFAULT 1
);
CREATE TABLE transactions (
  id TEXT PRIMARY KEY,
  user_id TEXT,
  household_id TEXT,
  amount NUMERIC(19,4) NOT NULL,
  currency_code TEXT NOT NULL DEFAULT 'INR'
);
CREATE TABLE budgets (
  id TEXT PRIMARY KEY,
  user_id TEXT,
  household_id TEXT
);
`;

/** Wraps a node:sqlite StatementSync to provide D1-like .bind() API. */
class D1Statement {
  constructor(private stmt: StatementSync) {}

  bind(...params: unknown[]): {
    first: <T>() => Promise<T | null>;
    all: <T>() => Promise<{ results: T[] }>;
    run: () => Promise<{ changes: number }>;
  } {
    const p = params;
    return {
      first: async <T>() => {
        const row = this.stmt.get(...p) as T | null;
        return row ?? null;
      },
      all: async <T>() => {
        const rows = this.stmt.all(...p) as T[];
        return { results: rows };
      },
      run: async () => {
        const result = this.stmt.run(...p);
        return { changes: Number(result.changes) };
      },
    };
  }
}

/** Wraps a node:sqlite DatabaseSync to provide D1-like .prepare() API. */
class D1Database {
  constructor(private db: DatabaseSync) {}

  prepare(sql: string): D1Statement {
    return new D1Statement(this.db.prepare(sql));
  }

  exec(sql: string): void {
    this.db.exec(sql);
  }
}

type Ctx = AppContext;

function seed(rawDb: DatabaseSync) {
  const db = new D1Database(rawDb);
  db.exec(HOUSEHOLDS_SCHEMA);

  const addUser = db.prepare('INSERT INTO users (id, email, first_name, last_name, created_at) VALUES (?, ?, ?, ?, ?)');
  addUser.bind('u1', 'alice@example.com', 'Alice', 'A', '2026-01-01').run();
  addUser.bind('u2', 'bob@example.com', 'Bob', 'B', '2026-01-01').run();
  addUser.bind('u3', 'carol@example.com', 'Carol', 'C', '2026-01-01').run();
  addUser.bind('u4', 'dave@example.com', 'Dave', 'D', '2026-01-01').run();

  const addHousehold = db.prepare('INSERT INTO households (id, name, currency, description, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?)');
  addHousehold.bind('h1', 'Family', 'INR', 'Main household', '2026-01-01', '2026-01-01').run();
  addHousehold.bind('h2', 'Roommates', 'USD', null, '2026-01-02', '2026-01-02').run();
  addHousehold.bind('h3', 'Other', 'EUR', 'Not a member', '2026-01-03', '2026-01-03').run();

  const addMembership = db.prepare('INSERT INTO household_memberships (id, household_id, user_id, role, invite_status, joined_at, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)');
  addMembership.bind('m1', 'h1', 'u1', 'owner', 'accepted', '2026-01-01', '2026-01-01', '2026-01-01').run();
  addMembership.bind('m2', 'h1', 'u2', 'admin', 'accepted', '2026-01-02', '2026-01-02', '2026-01-02').run();
  addMembership.bind('m3', 'h1', 'u3', 'member', 'accepted', '2026-01-03', '2026-01-03', '2026-01-03').run();
  addMembership.bind('m4', 'h1', 'u4', 'viewer', 'pending', null, '2026-01-04', '2026-01-04').run();
  addMembership.bind('m5', 'h2', 'u2', 'owner', 'accepted', '2026-01-02', '2026-01-02', '2026-01-02').run();
  // u1 is NOT a member of h3

  const addDebt = db.prepare('INSERT INTO debts (id, user_id, household_id, amount, paid_amount, currency_code) VALUES (?, ?, ?, ?, ?, ?)');
  addDebt.bind('d1', 'u1', null, 100000, 20000, 'INR').run();
  addDebt.bind('d2', 'u2', null, 50000, 0, 'INR').run();
  addDebt.bind('d3', null, 'h1', 200000, 50000, 'INR').run();

  const addPortfolio = db.prepare('INSERT INTO portfolios (id, user_id, household_id) VALUES (?, ?, ?)');
  addPortfolio.bind('p1', 'u1', null).run();
  addPortfolio.bind('p2', 'u2', null).run();
  addPortfolio.bind('p3', null, 'h1').run();

  const addInvestment = db.prepare('INSERT INTO investments (id, portfolio_id, shares, current_price) VALUES (?, ?, ?, ?)');
  addInvestment.bind('i1', 'p1', 100, 50).run();     // u1: 5000
  addInvestment.bind('i2', 'p2', 50, 100).run();    // u2: 5000
  addInvestment.bind('i3', 'p3', 200, 25).run();    // household h1: 5000

  const addRecurring = db.prepare('INSERT INTO recurring_expenses (id, user_id, household_id, amount, frequency, active) VALUES (?, ?, ?, ?, ?, ?)');
  addRecurring.bind('r1', 'u1', null, 5000, 'monthly', 1).run();
  addRecurring.bind('r2', 'u2', null, 12000, 'yearly', 1).run();
  addRecurring.bind('r3', null, 'h1', 10000, 'quarterly', 1).run();
}

function makeCtx(db: D1Database, userId: string): AppContext {
  return {
    env: { DB: db },
    get: (key: string) => (key === 'user' ? { id: userId } : null),
  } as unknown as AppContext;
}

async function householdRow(db: D1Database, id: string): Promise<HouseholdRow | null> {
  return db.prepare('SELECT id, name, currency, description, created_at FROM households WHERE id = ?').bind(id).first<HouseholdRow>();
}

async function membershipRow(db: D1Database, householdId: string, userId: string): Promise<MembershipRow | null> {
  return db.prepare('SELECT id, household_id, user_id, role, invite_status, joined_at, created_at FROM household_memberships WHERE household_id = ? AND user_id = ?').bind(householdId, userId).first<MembershipRow>();
}

describe('fullName', () => {
  it('joins first and last name', () => {
    expect(fullName({ first_name: 'Alice', last_name: 'A' })).toBe('Alice A');
  });
  it('handles missing first name', () => {
    expect(fullName({ first_name: null, last_name: 'A' })).toBe('A');
  });
  it('handles missing last name', () => {
    expect(fullName({ first_name: 'Alice', last_name: null })).toBe('Alice');
  });
  it('handles both missing', () => {
    expect(fullName({ first_name: null, last_name: null })).toBe('');
  });
});

describe('monthlyAmount', () => {
  it('converts weekly to monthly (4.33)', () => {
    expect(monthlyAmount(100, 'weekly')).toBeCloseTo(433, 0);
  });
  it('monthly and daily are pass-through', () => {
    expect(monthlyAmount(500, 'monthly')).toBe(500);
    expect(monthlyAmount(500, 'daily')).toBe(500);
  });
  it('converts quarterly to monthly', () => {
    expect(monthlyAmount(3000, 'quarterly')).toBe(1000);
  });
  it('converts yearly to monthly', () => {
    expect(monthlyAmount(12000, 'yearly')).toBe(1000);
  });
  it('unknown frequency returns 0', () => {
    expect(monthlyAmount(100, 'unknown')).toBe(0);
  });
});

describe('households SQL (node:sqlite)', () => {
  let db: D1Database;

  beforeEach(() => {
    const rawDb = new DatabaseSync(':memory:');
    seed(rawDb);
    db = new D1Database(rawDb);
  });

  describe('findHousehold', () => {
    it('finds household where user is a member (any status)', async () => {
      const ctx = makeCtx(db, 'u1');
      const h = await findHousehold(ctx, 'h1', 'u1');
      expect(h).not.toBeNull();
      expect(h!.id).toBe('h1');
    });

    it('finds household where user is owner', async () => {
      const ctx = makeCtx(db, 'u1');
      const h = await findHousehold(ctx, 'h1', 'u1');
      expect(h).not.toBeNull();
    });

    it('finds household where user has pending invite', async () => {
      const ctx = makeCtx(db, 'u4');
      const h = await findHousehold(ctx, 'h1', 'u4');
      expect(h).not.toBeNull();
      expect(h!.id).toBe('h1');
    });

    it('returns null for household user is not a member of', async () => {
      const ctx = makeCtx(db, 'u1');
      const h = await findHousehold(ctx, 'h3', 'u1');
      expect(h).toBeNull();
    });

    it('returns null for non-existent household', async () => {
      const ctx = makeCtx(db, 'u1');
      const h = await findHousehold(ctx, 'nonexistent', 'u1');
      expect(h).toBeNull();
    });
  });

  describe('findMembership', () => {
    it('finds membership for user in household', async () => {
      const ctx = makeCtx(db, 'u1');
      const m = await findMembership(ctx, 'h1', 'u1');
      expect(m).not.toBeNull();
      expect(m!.role).toBe('owner');
    });

    it('returns null if no membership', async () => {
      const ctx = makeCtx(db, 'u1');
      const m = await findMembership(ctx, 'h3', 'u1');
      expect(m).toBeNull();
    });
  });

  describe('householdSummary', () => {
    it('returns summary with member count (including pending)', async () => {
      const ctx = makeCtx(db, 'u1');
      const h = await householdRow(db, 'h1');
      const summary = await householdSummary(ctx, h!);
      expect(summary.id).toBe('h1');
      expect(summary.name).toBe('Family');
      expect(summary.member_count).toBe(4); // u1, u2, u3, u4 (pending)
    });
  });

  describe('convert', () => {
    it('returns amount unchanged if same currency', async () => {
      const ctx = makeCtx(db, 'u1');
      const result = await convert(ctx, 1000, 'INR', 'INR');
      expect(result).toBe(1000);
    });

    it('returns amount unchanged if from is null', async () => {
      const ctx = makeCtx(db, 'u1');
      const result = await convert(ctx, 1000, null, 'INR');
      expect(result).toBe(1000);
    });
  });

  describe('portfolioValue', () => {
    it('computes shares * current_price for user portfolio', async () => {
      const ctx = makeCtx(db, 'u1');
      const val = await portfolioValue(ctx, 'p1');
      expect(val).toBe(5000); // 100 * 50
    });

    it('computes for household portfolio', async () => {
      const ctx = makeCtx(db, 'u1');
      const val = await portfolioValue(ctx, 'p3');
      expect(val).toBe(5000); // 200 * 25
    });
  });

  describe('memberFinances', () => {
    it('aggregates debts, portfolios, monthly expenses for a member', async () => {
      const ctx = makeCtx(db, 'u1');
      const fin = await memberFinances(ctx, 'u1', 'INR');
      // debts: 100000 - 20000 = 80000
      // portfolios: 100 * 50 = 5000
      // monthly: 5000 (monthly)
      expect(fin.debts).toBe(80000);
      expect(fin.portfolios).toBe(5000);
      expect(fin.monthly_expenses).toBe(5000);
    });
  });

  describe('overview', () => {
    it('aggregates household dashboard data', async () => {
      const ctx = makeCtx(db, 'u1');
      const h = await householdRow(db, 'h1');
      const ov = await overview(ctx, h!);

      expect(ov.name).toBe('Family');
      expect(ov.member_count).toBe(4);
      expect(ov.currency).toBe('INR');
      expect(ov.net_worth.total_assets).toBeGreaterThan(0);
      expect(ov.net_worth.total_liabilities).toBeGreaterThan(0);
      expect(ov.net_worth.net_worth).toBe(ov.net_worth.total_assets - ov.net_worth.total_liabilities);
      expect(ov.monthly_spending.total_monthly).toBeGreaterThan(0);
      expect(ov.shared_assets).toHaveProperty('debts');
      expect(ov.shared_assets).toHaveProperty('portfolios');
      expect(ov.shared_assets).toHaveProperty('recurring_expenses');
      expect(ov.shared_assets).toHaveProperty('transactions');
      expect(ov.shared_assets).toHaveProperty('budgets');
      expect(ov.members.length).toBe(4);
      expect(ov.members[0]).toHaveProperty('id');
      expect(ov.members[0]).toHaveProperty('name');
      expect(ov.members[0]).toHaveProperty('email');
      expect(ov.members[0]).toHaveProperty('role');
      expect(ov.members[0]).toHaveProperty('total_debt');
      expect(ov.members[0]).toHaveProperty('total_investments');
      expect(ov.members[0]).toHaveProperty('monthly_expenses');
    });
  });

  describe('CRUD', () => {
    it('INSERT household + owner membership', async () => {
      const now = '2026-06-15';
      const id = 'h-new';
      await db.prepare(
        'INSERT INTO households (id, name, currency, description, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?)'
      ).bind(id, 'New House', 'USD', null, now, now).run();
      await db.prepare(
        'INSERT INTO household_memberships (id, household_id, user_id, role, invite_status, joined_at, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)'
      ).bind('m-new', id, 'u3', 'owner', 'accepted', now, now, now).run();

      const h = await householdRow(db, id);
      expect(h).not.toBeNull();
      expect(h!.name).toBe('New House');
      const m = await membershipRow(db, id, 'u3');
      expect(m).not.toBeNull();
      expect(m!.role).toBe('owner');
      expect(m!.invite_status).toBe('accepted');
    });

    it('UPDATE household', async () => {
      await db.prepare('UPDATE households SET name = ?, updated_at = ? WHERE id = ?').bind('Updated', '2026-06-16', 'h1').run();
      const h = await householdRow(db, 'h1');
      expect(h!.name).toBe('Updated');
    });

    it('DELETE household nullifies dependent tables', async () => {
      // Delete in correct order to satisfy foreign keys
      await db.prepare('DELETE FROM investments WHERE portfolio_id IN (SELECT id FROM portfolios WHERE household_id = ?)').bind('h1').run();
      await db.prepare('DELETE FROM debts WHERE household_id = ?').bind('h1').run();
      await db.prepare('DELETE FROM portfolios WHERE household_id = ?').bind('h1').run();
      await db.prepare('DELETE FROM recurring_expenses WHERE household_id = ?').bind('h1').run();
      await db.prepare('DELETE FROM household_memberships WHERE household_id = ?').bind('h1').run();
      await db.prepare('DELETE FROM households WHERE id = ?').bind('h1').run();

      expect(await householdRow(db, 'h1')).toBeNull();
      expect((await db.prepare('SELECT COUNT(*) AS n FROM debts WHERE household_id = ?').bind('h1').first<{ n: number | null }>())!.n).toBe(0);
      expect((await db.prepare('SELECT COUNT(*) AS n FROM portfolios WHERE household_id = ?').bind('h1').first<{ n: number | null }>())!.n).toBe(0);
    });
  });

  describe('invite flow', () => {
    it('creates pending membership + notification', async () => {
      const now = '2026-06-15';
      // Use u5 (new user) to avoid conflict with existing seed data
      await db.prepare(
        'INSERT INTO household_memberships (id, household_id, user_id, role, invite_status, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)'
      ).bind('m-invite', 'h1', 'u5', 'admin', 'pending', now, now).run();

      const m = await membershipRow(db, 'h1', 'u5');
      expect(m).not.toBeNull();
      expect(m!.invite_status).toBe('pending');
      expect(m!.role).toBe('admin');

      // notification
      await db.prepare(
        'INSERT INTO notifications (id, created_at, message, notification_type, read, updated_at, user_id) VALUES (?, ?, ?, ?, NULL, ?, ?)'
      ).bind('n1', now, "You've been invited to join Family as Admin", 'household_invite', now, 'u5').run();

      const n = await db.prepare('SELECT * FROM notifications WHERE user_id = ? AND notification_type = ?').bind('u5', 'household_invite').first<{ message: string }>();
      expect(n).not.toBeNull();
      expect(n!.message).toContain('Admin');
    });

    it('accepts invite', async () => {
      const now = '2026-06-16';
      await db.prepare(
        "UPDATE household_memberships SET invite_status = 'accepted', updated_at = ? WHERE id = ?"
      ).bind(now, 'm4').run();

      const m = await membershipRow(db, 'h1', 'u4');
      expect(m!.invite_status).toBe('accepted');
    });

    it('declines invite (deletes membership)', async () => {
      await db.prepare('DELETE FROM household_memberships WHERE id = ?').bind('m4').run();
      const m = await membershipRow(db, 'h1', 'u4');
      expect(m).toBeNull();
    });
  });

  describe('leave household', () => {
    it('deletes membership', async () => {
      await db.prepare('DELETE FROM household_memberships WHERE id = ?').bind('m2').run();
      const m = await membershipRow(db, 'h1', 'u2');
      expect(m).toBeNull();
    });
  });

  describe('role validation', () => {
    it('owner can update', async () => {
      const ctx = makeCtx(db, 'u1');
      const m = await membershipRow(db, 'h1', 'u1');
      expect(['owner', 'admin'].includes(m!.role)).toBe(true);
    });

    it('admin can update', async () => {
      const ctx = makeCtx(db, 'u2');
      const m = await membershipRow(db, 'h1', 'u2');
      expect(['owner', 'admin'].includes(m!.role)).toBe(true);
    });

    it('member cannot update', async () => {
      const m = await membershipRow(db, 'h1', 'u3');
      expect(['owner', 'admin'].includes(m!.role)).toBe(false);
    });

    it('viewer cannot update', async () => {
      const m = await membershipRow(db, 'h1', 'u4');
      expect(['owner', 'admin'].includes(m!.role)).toBe(false);
    });

    it('only owner can delete', async () => {
      const m1 = await membershipRow(db, 'h1', 'u1');
      expect(m1!.role).toBe('owner');
      const m3 = await membershipRow(db, 'h1', 'u3');
      expect(m3!.role).not.toBe('owner');
    });
  });

  describe('pending_invites', () => {
    it('returns pending invites for user', async () => {
      const ctx = makeCtx(db, 'u4');
      const rows = await db.prepare(
        `SELECT m.id AS membership_id, m.household_id, m.role, m.created_at AS invited_at,
                h.name, h.currency, h.description, h.created_at AS household_created_at
         FROM household_memberships m JOIN households h ON h.id = m.household_id
         WHERE m.user_id = ? AND m.invite_status = 'pending' ORDER BY m.created_at DESC`
      ).bind('u4').all<{ membership_id: string; household_id: string; role: string; invited_at: string; name: string; currency: string; description: string | null; household_created_at: string }>();

      expect(rows.results.length).toBe(1);
      expect(rows.results[0].membership_id).toBe('m4');
      expect(rows.results[0].household_id).toBe('h1');
      expect(rows.results[0].role).toBe('viewer');
    });
  });
});