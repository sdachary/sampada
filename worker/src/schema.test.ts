// Schema invariants — checks the worker's SQL against the migrations.
//
// `transactions.user_id` is NOT NULL, and three INSERT paths did not set it
// (the quick log, the CSV bulk import and the statement import). Every write
// failed with "NOT NULL constraint failed" — and nobody noticed, because the
// live D1 had no users left to reach those endpoints. This check is the
// guard: it reads the migrations for the NOT NULL columns and the worker
// source for the INSERTs, so the class of bug cannot come back silently.

import { describe, expect, it } from 'vitest';
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { join } from 'node:path';

const migrationsDir = fileURLToPath(new URL('../migrations', import.meta.url));
const srcDir = fileURLToPath(new URL('.', import.meta.url));

function readMigrations(): string {
  return readdirSync(migrationsDir)
    .filter((f) => f.endsWith('.sql'))
    .sort()
    .map((f) => readFileSync(join(migrationsDir, f), 'utf8'))
    .join('\n');
}

function sourceFiles(dir: string): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) out.push(...sourceFiles(full));
    else if (entry.endsWith('.ts') && !entry.endsWith('.test.ts')) out.push(full);
  }
  return out;
}

/** Tables whose user_id column is NOT NULL. */
function tablesWithRequiredUserId(sql: string): Set<string> {
  const out = new Set<string>();
  for (const m of sql.matchAll(/CREATE TABLE (?:IF NOT EXISTS )?(\w+) \((.*?)\n\);/gs)) {
    for (const line of m[2].split('\n')) {
      if (/^\s*user_id\s+TEXT\s+NOT NULL/i.test(line)) out.add(m[1]);
    }
  }
  return out;
}

describe('every INSERT sets the columns the schema demands', () => {
  const sql = readMigrations();
  const required = tablesWithRequiredUserId(sql);

  it('found the NOT NULL user_id tables to check against', () => {
    // If the migrations ever move, this test must not quietly check nothing.
    expect(required.size).toBeGreaterThan(10);
    expect(required.has('transactions')).toBe(true);
  });

  it('sets user_id in every INSERT into a table that requires it', () => {
    const missing: string[] = [];
    for (const file of sourceFiles(srcDir)) {
      const source = readFileSync(file, 'utf8');
      for (const m of source.matchAll(/INSERT INTO (\w+)\s*\((.*?)\)\s*VALUES/gs)) {
        const [, table, columns] = m;
        if (!required.has(table)) continue;
        if (!/\buser_id\b/i.test(columns)) {
          missing.push(`${file.replace(srcDir, 'src/')}:${source.slice(0, m.index).split('\n').length} → ${table}`);
        }
      }
    }
    expect(missing).toEqual([]);
  });
});
