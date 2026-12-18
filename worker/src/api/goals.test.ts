// Goals router characterization tests — wave 1 of task 346.
//
// The thing under test is the projection math and the validation logic.
// We use a real SQLite (node:sqlite) for the SQL paths, because the
// balance between income, top-ups and compounding is the contract the
// SPA expects.

import { describe, expect, it, beforeEach } from 'vitest';
import { DatabaseSync } from 'node:sqlite';
import {
  topUpMonthly, blendedCagr, projectionOf, riskComparisonOf,
  validateGoal, integerOf, sourceOf, goalJson,
  ALLOCATIONS, TOP_UP_FREQUENCIES, PRESETS,
} from './goals';

const GOALS_SCHEMA = `
CREATE TABLE goals (
  id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL,
  name TEXT NOT NULL,
  target_amount NUMERIC(19,4) NOT NULL,
  target_year INTEGER NOT NULL,
  currency_code TEXT DEFAULT 'INR',
  monthly_sip NUMERIC(19,4) DEFAULT 0,
  top_up_amount NUMERIC(19,4) DEFAULT 0,
  top_up_frequency TEXT DEFAULT 'none',
  allocation TEXT DEFAULT 'moderate',
  equity_growth NUMERIC(19,4) DEFAULT 12,
  debt_growth NUMERIC(19,4) DEFAULT 7,
  gold_growth NUMERIC(19,4) DEFAULT 8,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);`;

type GoalRow = {
  id: string; user_id: string; name: string;
  target_amount: number; target_year: number;
  currency_code: string | null;
  monthly_sip: number | null; top_up_amount: number | null;
  top_up_frequency: string; allocation: string;
  equity_growth: number | null; debt_growth: number | null; gold_growth: number | null;
  created_at: string; updated_at: string;
};

function seedGoals(db: DatabaseSync) {
  db.exec(GOALS_SCHEMA);
  const add = db.prepare(
    'INSERT INTO goals (id, user_id, name, target_amount, target_year, currency_code, monthly_sip, top_up_amount, top_up_frequency, allocation, equity_growth, debt_growth, gold_growth, created_at, updated_at)'
    + ' VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)',
  );
  // Goal: 50L target in 2030, 20k SIP, 5k yearly top-up, moderate
  add.run('g1', 'u1', 'Retirement', 5000000, 2030, 'INR', 20000, 5000, 'yearly', 'moderate', 12, 7, 8, '2026-01-01', '2026-01-01');
  // Goal: 10L target in 2028, no top-up, aggressive (created later)
  add.run('g2', 'u1', 'House down-payment', 1000000, 2028, 'INR', 15000, 0, 'none', 'aggressive', 15, 8, 5, '2026-01-02', '2026-01-02');
  // Another user's goal
  add.run('g3', 'u2', 'Other', 100000, 2027, 'USD', 5000, 0, 'none', 'conservative', 10, 5, 3, '2026-01-01', '2026-01-01');
}

function goalRow(db: DatabaseSync, id: string): GoalRow | null {
  return db.prepare('SELECT * FROM goals WHERE id = ?').get(id) as GoalRow | null;
}

describe('topUpMonthly', () => {
  it('converts yearly to monthly', () => {
    expect(topUpMonthly({ top_up_amount: 12000, top_up_frequency: 'yearly' } as any)).toBe(1000);
  });
  it('converts quarterly to monthly', () => {
    expect(topUpMonthly({ top_up_amount: 3000, top_up_frequency: 'quarterly' } as any)).toBe(1000);
  });
  it('monthly and daily are pass-through', () => {
    expect(topUpMonthly({ top_up_amount: 500, top_up_frequency: 'monthly' } as any)).toBe(500);
    expect(topUpMonthly({ top_up_amount: 500, top_up_frequency: 'daily' } as any)).toBe(500);
  });
  it('weekly uses 4.33 weeks/month', () => {
    expect(topUpMonthly({ top_up_amount: 100, top_up_frequency: 'weekly' } as any)).toBeCloseTo(433, 0);
  });
  it('unknown frequency returns 0', () => {
    expect(topUpMonthly({ top_up_amount: 100, top_up_frequency: 'unknown' } as any)).toBe(0);
  });
});

describe('blendedCagr', () => {
  it('weights by allocation preset', () => {
    const preset = { equity: 50, debt: 30, gold: 20 };
    const result = blendedCagr(preset, 12, 7, 8);
    // 0.5*12 + 0.3*7 + 0.2*8 = 6 + 2.1 + 1.6 = 9.7
    expect(result).toBeCloseTo(9.7, 10);
  });
  it('conservative preset: 30/50/20', () => {
    const preset = { equity: 30, debt: 50, gold: 20 };
    const result = blendedCagr(preset, 12, 7, 8);
    // 0.3*12 + 0.5*7 + 0.2*8 = 3.6 + 3.5 + 1.6 = 8.7
    expect(result).toBeCloseTo(8.7, 10);
  });
});

describe('projectionOf', () => {
  it('returns empty projection if target year is in the past', () => {
    const g = { target_amount: 100, target_year: 2020, monthly_sip: 1000, top_up_amount: 0, top_up_frequency: 'none', allocation: 'moderate', equity_growth: 12, debt_growth: 7, gold_growth: 8 } as GoalRow;
    const result = projectionOf(g, 2026);
    expect(result.projection).toEqual([{ year: 2026, projected_corpus: 0, goal_target: 100 }]);
    expect(result.final_corpus).toBe(0);
  });

  it('projects monthly SIP with compounding', () => {
    const g = { target_amount: 1000000, target_year: 2028, monthly_sip: 10000, top_up_amount: 0, top_up_frequency: 'none', allocation: 'moderate', equity_growth: 12, debt_growth: 7, gold_growth: 8 } as GoalRow;
    const result = projectionOf(g, 2026);
    // 2 years = 24 months
    expect(result.projection.length).toBeGreaterThanOrEqual(2);
    expect(result.final_corpus).toBeGreaterThan(0);
    // Corpus should be roughly 10000 * 24 * (1 + rate)^something > 240000
    expect(result.final_corpus).toBeGreaterThan(240000);
  });

  it('includes top-up in projection', () => {
    const g1 = { target_amount: 1000000, target_year: 2028, monthly_sip: 10000, top_up_amount: 0, top_up_frequency: 'none', allocation: 'moderate', equity_growth: 12, debt_growth: 7, gold_growth: 8 } as GoalRow;
    const g2 = { ...g1, top_up_amount: 12000, top_up_frequency: 'yearly' };
    const r1 = projectionOf(g1, 2026);
    const r2 = projectionOf(g2, 2026);
    expect(r2.final_corpus).toBeGreaterThan(r1.final_corpus);
  });
});

describe('riskComparisonOf', () => {
  it('returns all three allocations with blended_cagr', () => {
    const g = { target_amount: 1000000, target_year: 2028, monthly_sip: 10000, top_up_amount: 0, top_up_frequency: 'none', allocation: 'moderate', equity_growth: 12, debt_growth: 7, gold_growth: 8 } as GoalRow;
    const result = riskComparisonOf(g, 2026);
    expect(Object.keys(result)).toEqual(['conservative', 'moderate', 'aggressive']);
    for (const name of ['conservative', 'moderate', 'aggressive']) {
      expect(result[name]).toHaveProperty('points');
      expect(result[name]).toHaveProperty('final_corpus');
      expect(result[name]).toHaveProperty('blended_cagr');
      expect(result[name]).toHaveProperty('equity_pct');
      expect(result[name]).toHaveProperty('debt_pct');
      expect(result[name]).toHaveProperty('gold_pct');
    }
  });
});

describe('validateGoal', () => {
  it('accepts a valid goal', () => {
    const candidate = {
      name: 'Retirement', target_amount: 5000000, target_year: 2030,
      monthly_sip: 20000, allocation: 'moderate',
      top_up_frequency: 'yearly', currency_code: 'INR',
    };
    expect(validateGoal(candidate)).toEqual([]);
  });

  it('rejects blank name', () => {
    const c = { name: '  ', target_amount: 100, target_year: 2030, monthly_sip: 100, allocation: 'moderate', top_up_frequency: 'none', currency_code: 'INR' };
    expect(validateGoal(c)).toContain("Name can't be blank");
  });

  it('rejects zero/negative target', () => {
    expect(validateGoal({ name: 'x', target_amount: 0, target_year: 2030, monthly_sip: 100, allocation: 'moderate', top_up_frequency: 'none', currency_code: 'INR' })).toContain('Target amount must be greater than 0');
    expect(validateGoal({ name: 'x', target_amount: -1, target_year: 2030, monthly_sip: 100, allocation: 'moderate', top_up_frequency: 'none', currency_code: 'INR' })).toContain('Target amount must be greater than 0');
  });

  it('rejects target year out of bounds', () => {
    expect(validateGoal({ name: 'x', target_amount: 100, target_year: 2020, monthly_sip: 100, allocation: 'moderate', top_up_frequency: 'none', currency_code: 'INR' })).toContain('Target year must be greater than 2020');
    expect(validateGoal({ name: 'x', target_amount: 100, target_year: 2080, monthly_sip: 100, allocation: 'moderate', top_up_frequency: 'none', currency_code: 'INR' })).toContain('Target year must be less than 2080');
  });

  it('rejects negative monthly SIP', () => {
    expect(validateGoal({ name: 'x', target_amount: 100, target_year: 2030, monthly_sip: -1, allocation: 'moderate', top_up_frequency: 'none', currency_code: 'INR' })).toContain('Monthly sip must be greater than or equal to 0');
  });

  it('rejects unknown allocation and top-up frequency', () => {
    expect(validateGoal({ name: 'x', target_amount: 100, target_year: 2030, monthly_sip: 100, allocation: 'unknown', top_up_frequency: 'none', currency_code: 'INR' })).toContain('Allocation is not included in the list');
    expect(validateGoal({ name: 'x', target_amount: 100, target_year: 2030, monthly_sip: 100, allocation: 'moderate', top_up_frequency: 'unknown', currency_code: 'INR' })).toContain('Top up frequency is not included in the list');
  });

  it('rejects unknown currency', () => {
    expect(validateGoal({ name: 'x', target_amount: 100, target_year: 2030, monthly_sip: 100, allocation: 'moderate', top_up_frequency: 'none', currency_code: 'XYZ' })).toContain('Currency code is not included in the list');
  });
});

describe('integerOf', () => {
  it('parses numbers and truncates', () => {
    expect(integerOf(2028)).toBe(2028);
    expect(integerOf('2028')).toBe(2028);
    expect(integerOf(2028.9)).toBe(2028);
  });
  it('returns null for undefined/null/empty', () => {
    expect(integerOf(undefined)).toBeNull();
    expect(integerOf(null)).toBeNull();
    expect(integerOf('')).toBeNull();
  });
});

describe('sourceOf', () => {
  it('extracts goal from body.goal or uses body directly', () => {
    expect(sourceOf({ goal: { name: 'A' } })).toEqual({ name: 'A' });
    expect(sourceOf({ name: 'B' })).toEqual({ name: 'B' });
  });
});

describe('goalJson', () => {
  it('serializes a goal with all computed fields', () => {
    const g: GoalRow = {
      id: 'g1', user_id: 'u1', name: 'Retirement',
      target_amount: 5000000, target_year: 2030, currency_code: 'INR',
      monthly_sip: 20000, top_up_amount: 5000, top_up_frequency: 'yearly', allocation: 'moderate',
      equity_growth: 12, debt_growth: 7, gold_growth: 8,
      created_at: '2026-01-01', updated_at: '2026-01-01',
    };
    const json = goalJson(g);
    expect(json.id).toBe('g1');
    expect(json.name).toBe('Retirement');
    expect(json.target_amount).toBe(5000000);
    expect(json.projection).toBeDefined();
    expect(json.final_corpus).toBeDefined();
    expect(json.risk_comparison).toBeDefined();
    expect(json.years_remaining).toBe(4); // 2030 - 2026
  });
});

describe('goals SQL (node:sqlite)', () => {
  let db: DatabaseSync;

  beforeEach(() => {
    db = new DatabaseSync(':memory:');
    seedGoals(db);
  });

  it('SELECT * WHERE user_id = ? orders by created_at DESC', () => {
    const rows = db.prepare('SELECT * FROM goals WHERE user_id = ? ORDER BY created_at DESC').all('u1') as GoalRow[];
    expect(rows.length).toBe(2);
    expect(rows[0].id).toBe('g2'); // later created_at
    expect(rows[1].id).toBe('g1');
  });

  it('SELECT * WHERE id = ? AND user_id = ?', () => {
    const row = db.prepare('SELECT * FROM goals WHERE id = ? AND user_id = ?').get('g1', 'u1') as GoalRow | null;
    expect(row).not.toBeNull();
    expect(row!.name).toBe('Retirement');
  });

  it('does not return another user\'s goal', () => {
    const row = db.prepare('SELECT * FROM goals WHERE id = ? AND user_id = ?').get('g1', 'u2');
    expect(row).toBeUndefined();
  });

  it('INSERT with all fields', () => {
    const add = db.prepare(
      'INSERT INTO goals (id, user_id, name, target_amount, target_year, currency_code, monthly_sip, top_up_amount, top_up_frequency, allocation, equity_growth, debt_growth, gold_growth, created_at, updated_at)'
      + ' VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)',
    );
    const now = '2026-06-15';
    add.run('g4', 'u1', 'New Goal', 100000, 2027, 'USD', 5000, 0, 'none', 'conservative', 10, 5, 3, now, now);
    const row = goalRow(db, 'g4');
    expect(row).not.toBeNull();
    expect(row!.name).toBe('New Goal');
  });

  it('UPDATE updates only the changed fields', () => {
    db.prepare('UPDATE goals SET name = ?, updated_at = ? WHERE id = ?').run('Updated', '2026-06-16', 'g1');
    const row = goalRow(db, 'g1');
    expect(row!.name).toBe('Updated');
  });

  it('DELETE removes the goal', () => {
    const result = db.prepare('DELETE FROM goals WHERE id = ? AND user_id = ?').run('g1', 'u1');
    expect(result.changes).toBe(1);
    expect(goalRow(db, 'g1')).toBeUndefined();
  });
});