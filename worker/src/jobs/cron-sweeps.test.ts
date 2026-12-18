// Cron sweep characterization tests — wave 6 of task 346.
//
// The job bodies' SQL is the contract the Rust port must reproduce. The real
// functions run against node:sqlite through the shared D1 shim; only outbound
// handlers are stubbed.

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  checkDeletions, cleanupStatementImports, purgeDeadLetters, purgeExpiredSessions,
} from './maintenance';
import {
  drainDue, enqueue, outcomeFor, QUEUED_HANDLERS, type QueueJobType,
} from './queue';
import { D1Database, openD1 } from '../api/test-d1';

const SCHEMA = `
CREATE TABLE sessions (
  token TEXT PRIMARY KEY, user_id TEXT NOT NULL, expires_at TEXT NOT NULL, revoked_at TEXT
);
CREATE TABLE statement_imports (id TEXT PRIMARY KEY, status TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE deletion_requests (id TEXT PRIMARY KEY, status TEXT NOT NULL, scheduled_for TEXT NOT NULL);
CREATE TABLE job_queue (
  id TEXT PRIMARY KEY, type TEXT NOT NULL, payload TEXT NOT NULL, run_at TEXT NOT NULL,
  max_attempts INTEGER NOT NULL, attempts INTEGER NOT NULL DEFAULT 0,
  processed_at TEXT, last_error TEXT, created_at TEXT NOT NULL
);
`;

const NOW = new Date('2026-06-15T12:00:00Z');
let db: D1Database;

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(NOW);
  db = openD1(SCHEMA);
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

function env() { return { DB: db } as never; }
const rows = async (sql: string, ...params: unknown[]) =>
  (await db.prepare(sql).bind(...params).all()).results as Array<Record<string, unknown>>;

async function addSession(id: string, expiresAt: string, revokedAt: string | null) {
  await db.prepare('INSERT INTO sessions (token, user_id, expires_at, revoked_at) VALUES (?, ?, ?, ?)')
    .bind(id, 'u1', expiresAt, revokedAt).run();
}
async function addJob(id: string, type: string, opts: {
  runAt?: string; attempts?: number; max?: number; processedAt?: string | null; error?: string | null;
} = {}) {
  await db.prepare('INSERT INTO job_queue (id, type, payload, run_at, max_attempts, attempts, processed_at, last_error, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)')
    .bind(id, type, '{"x":1}', opts.runAt ?? '2026-06-15T00:00:00.000Z', opts.max ?? 3,
      opts.attempts ?? 0, opts.processedAt ?? null, opts.error ?? null, '2026-06-15T00:00:00.000Z').run();
}

describe('session / dead-letter / import sweeps', () => {
  it('purges expired and revoked sessions but keeps live ones', async () => {
    await addSession('expired', '2026-01-01T00:00:00Z', null);
    await addSession('revoked', '2027-01-01T00:00:00Z', '2026-06-01T00:00:00Z');
    await addSession('live', '2027-01-01T00:00:00Z', null);
    await purgeExpiredSessions(env(), NOW);
    expect((await rows('SELECT token FROM sessions')).map((r) => r.token)).toEqual(['live']);
  });

  it('dead-letters only exhausted, errored rows past the 14-day cutoff', async () => {
    await addJob('dead', 'x', { processedAt: '2026-06-01T00:00:00Z', attempts: 3, max: 3, error: 'boom' });
    await addJob('success', 'x', { processedAt: '2026-06-01T00:00:00Z', attempts: 3, max: 3 });
    await addJob('retries-left', 'x', { processedAt: '2026-06-01T00:00:00Z', attempts: 1, max: 3, error: 'boom' });
    await addJob('recent', 'x', { processedAt: '2026-06-14T00:00:00Z', attempts: 3, max: 3, error: 'boom' });
    await purgeDeadLetters(env(), NOW);
    expect((await rows('SELECT id FROM job_queue')).map((r) => r.id).sort())
      .toEqual(['recent', 'retries-left', 'success']);
  });

  it('drops only done/failed imports older than 24h', async () => {
    const add = db.prepare('INSERT INTO statement_imports (id, status, updated_at) VALUES (?, ?, ?)');
    await add.bind('old-done', 'done', '2026-06-14T00:00:00Z').run();
    await add.bind('old-failed', 'failed', '2026-06-14T00:00:00Z').run();
    await add.bind('recent-done', 'done', '2026-06-15T06:00:00Z').run();
    await add.bind('old-pending', 'pending', '2026-06-14T00:00:00Z').run();
    await cleanupStatementImports(env(), NOW);
    expect((await rows('SELECT id FROM statement_imports')).map((r) => r.id).sort())
      .toEqual(['old-pending', 'recent-done']);
  });

  it('enqueues process_deletion only for due pending requests', async () => {
    const add = db.prepare('INSERT INTO deletion_requests (id, status, scheduled_for) VALUES (?, ?, ?)');
    await add.bind('r1', 'pending', '2026-06-01T00:00:00Z').run();
    await add.bind('r2', 'pending', '2026-07-01T00:00:00Z').run();
    await add.bind('r3', 'completed', '2026-06-01T00:00:00Z').run();
    await checkDeletions(env(), NOW);
    const jobs = await rows('SELECT type, payload FROM job_queue');
    expect(jobs).toHaveLength(1);
    expect(jobs[0]).toMatchObject({ type: 'process_deletion', payload: '{"request_id":"r1"}' });
  });
});

describe('queue', () => {
  it('enqueue stores JSON payload, run_at and max_attempts', async () => {
    const id = await enqueue(env(), 'process_deletion', { request_id: 'r1' }, {
      runAt: new Date('2026-06-20T00:00:00Z'), maxAttempts: 5,
    });
    const row = (await rows('SELECT * FROM job_queue WHERE id = ?', id))[0];
    expect(row).toMatchObject({
      type: 'process_deletion', payload: '{"request_id":"r1"}',
      run_at: '2026-06-20T00:00:00.000Z', max_attempts: 5, attempts: 0,
    });
  });

  it('drainDue processes successes and leaves retryable failures open', async () => {
    const original = QUEUED_HANDLERS.expense_reminder;
    QUEUED_HANDLERS.expense_reminder = vi.fn().mockResolvedValue(undefined);
    try {
      await addJob('ok', 'expense_reminder');
      await addJob('bad', 'unknown_type' as QueueJobType);
      expect(await drainDue(env(), NOW)).toEqual({ processed: 1, failed: 1 });
      const okRow = (await rows('SELECT * FROM job_queue WHERE id = ?', 'ok'))[0];
      const badRow = (await rows('SELECT * FROM job_queue WHERE id = ?', 'bad'))[0];
      expect(okRow).toMatchObject({ attempts: 1, processed_at: '2026-06-15T12:00:00.000Z' });
      expect(badRow).toMatchObject({ attempts: 1, processed_at: null });
      expect(String(badRow.last_error)).toContain('no handler for type');
    } finally {
      QUEUED_HANDLERS.expense_reminder = original;
    }
  });

  it('drainDue dead-letters a failure at max_attempts', async () => {
    await addJob('exhausted', 'unknown_type' as QueueJobType, { attempts: 2, max: 3 });
    await drainDue(env(), NOW);
    expect((await rows('SELECT * FROM job_queue WHERE id = ?', 'exhausted'))[0])
      .toMatchObject({ attempts: 3, processed_at: '2026-06-15T12:00:00.000Z' });
  });

  it('outcomeFor decides retry vs dead letter from attempts', () => {
    expect(outcomeFor(1, 3)).toEqual({ dead: false, retry: true });
    expect(outcomeFor(3, 3)).toEqual({ dead: true, retry: false });
    expect(outcomeFor(5, 3)).toEqual({ dead: true, retry: false });
  });
});
