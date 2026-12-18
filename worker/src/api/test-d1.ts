// Shared D1 shim over node:sqlite for the task 346 router characterization
// suites. node:sqlite binds positionally; D1 binds first, then runs. Both
// `.all()` on the statement and `.bind(...).all()` are supported because the
// routers use both forms.

import { DatabaseSync, StatementSync } from 'node:sqlite';

class D1Statement {
  constructor(private stmt: StatementSync) {}

  private bound(...params: unknown[]) {
    const p = params;
    return {
      first: async <T>() => (this.stmt.get(...p) as T | undefined) ?? null,
      all: async <T>() => ({ results: this.stmt.all(...p) as T[] }),
      run: async () => {
        const changes = Number(this.stmt.run(...p).changes);
        return { changes, meta: { changes } };
      },
    };
  }

  bind(...params: unknown[]) { return this.bound(...params); }
  first<T>() { return this.bound().first<T>(); }
  all<T>() { return this.bound().all<T>(); }
  run() { return this.bound().run(); }
}

export class D1Database {
  constructor(private db: DatabaseSync) {}
  prepare(sql: string) { return new D1Statement(this.db.prepare(sql)); }
  exec(sql: string) { this.db.exec(sql); }
}

export function openD1(schema: string): D1Database {
  const db = new D1Database(new DatabaseSync(':memory:'));
  db.exec(schema);
  return db;
}

export async function seedSession(db: D1Database, token: string, userId: string) {
  const { sha256Hex } = await import('../session');
  const future = new Date(Date.now() + 600_000).toISOString();
  await db.prepare('INSERT INTO sessions (token, user_id, expires_at, revoked_at) VALUES (?, ?, ?, ?)')
    .bind(await sha256Hex(token), userId, future, null).run();
}
