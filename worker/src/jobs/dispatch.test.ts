import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import {
  DAILY_CRON, HALF_HOUR_CRON, HANDLERS, handleScheduled, jobsForCron, runJob,
  type JobHandler, type JobName,
} from './dispatch';

const utc = (h: number, m: number, day: number): Date => {
  // day: 0 Sun .. 6 Sat — pick Nov 2026 (starts on a Sunday) so date = day + 1
  return new Date(Date.UTC(2026, 10, day + 1, h, m, 0));
};

describe('jobsForCron', () => {
  it('every half hour always runs check_deletions, and only it at :30', () => {
    expect(jobsForCron(HALF_HOUR_CRON, utc(5, 30, 1))).toEqual(['check_deletions']);
  });

  it('at minute 0 runs the hourly maintenance set', () => {
    const jobs = jobsForCron(HALF_HOUR_CRON, utc(5, 0, 2));
    expect(jobs).toContain('check_deletions');
    expect(jobs).toContain('sync_cleaner');
    expect(jobs).toContain('cleanup_statement_imports');
    expect(jobs).toContain('purge_expired_sessions');
    expect(jobs).toContain('purge_dead_letters');
    expect(jobs).toContain('price_refresh');
  });

  it('does not run the hygiene purges at :30', () => {
    const jobs = jobsForCron(HALF_HOUR_CRON, utc(5, 30, 2));
    expect(jobs).not.toContain('purge_expired_sessions');
    expect(jobs).not.toContain('purge_dead_letters');
  });

  it('exchange_rate_sync fires when UTC hour % 6 == 0', () => {
    expect(jobsForCron(HALF_HOUR_CRON, utc(0, 0, 2))).toContain('exchange_rate_sync');
    expect(jobsForCron(HALF_HOUR_CRON, utc(18, 0, 2))).toContain('exchange_rate_sync');
    expect(jobsForCron(HALF_HOUR_CRON, utc(7, 0, 2))).not.toContain('exchange_rate_sync');
  });

  it('import_market_data fires 21:00 UTC Mon–Fri only', () => {
    expect(jobsForCron(HALF_HOUR_CRON, utc(21, 0, 1))).toContain('import_market_data'); // Mon
    expect(jobsForCron(HALF_HOUR_CRON, utc(21, 0, 5))).toContain('import_market_data'); // Fri
    expect(jobsForCron(HALF_HOUR_CRON, utc(21, 0, 6))).not.toContain('import_market_data'); // Sat
    expect(jobsForCron(HALF_HOUR_CRON, utc(20, 0, 1))).not.toContain('import_market_data');
  });

  it('daily cron dispatches by hour', () => {
    expect(jobsForCron(DAILY_CRON, utc(2, 0, 3))).toEqual(['security_health_check']);
    expect(jobsForCron(DAILY_CRON, utc(3, 0, 3))).toEqual(['database_backup']);
    expect(jobsForCron(DAILY_CRON, utc(4, 0, 3))).toEqual(['net_worth_snapshot']);
    expect(jobsForCron(DAILY_CRON, utc(9, 0, 3))).toEqual(['expense_reminder_check']);
    expect(jobsForCron(DAILY_CRON, utc(5, 0, 3))).toEqual([]);
  });

  it('unknown cron patterns fire nothing', () => {
    expect(jobsForCron('* * * * *', utc(3, 0, 3))).toEqual([]);
  });
});

describe('cron trigger config', () => {
  it('registers exactly the two patterns the dispatcher understands', () => {
    const toml = readFileSync(fileURLToPath(new URL('../../wrangler.toml', import.meta.url)), 'utf8');
    expect(toml).toContain(`crons = ["${HALF_HOUR_CRON}", "${DAILY_CRON}"]`);
    expect(jobsForCron('*/15 * * * *', utc(3, 0, 3))).toEqual([]);
  });
});

describe('HANDLERS / runJob / handleScheduled', () => {
  const names: JobName[] = [
    'check_deletions', 'sync_cleaner', 'cleanup_statement_imports',
    'purge_expired_sessions', 'purge_dead_letters', 'price_refresh',
    'exchange_rate_sync', 'import_market_data', 'security_health_check',
    'database_backup', 'net_worth_snapshot', 'expense_reminder_check',
  ];
  let originals: Record<string, JobHandler>;
  const env = { DB: {} } as never;

  beforeEach(() => {
    originals = { ...HANDLERS };
    for (const name of names) HANDLERS[name] = vi.fn().mockResolvedValue(undefined);
    vi.spyOn(console, 'log').mockImplementation(() => {});
    vi.spyOn(console, 'error').mockImplementation(() => {});
  });

  afterEach(() => {
    for (const name of names) HANDLERS[name] = originals[name];
    vi.restoreAllMocks();
  });

  it('maps every JobName to a handler', () => {
    expect(Object.keys(HANDLERS).sort()).toEqual([...names].sort());
  });

  it('runJob passes env + now and logs ok', async () => {
    const now = new Date('2026-06-15T00:00:00Z');
    expect(await runJob('check_deletions', env, now)).toBe('ok');
    expect(HANDLERS.check_deletions).toHaveBeenCalledWith(env, now);
    expect(console.log).toHaveBeenCalledWith(expect.stringContaining('"status":"ok"'));
  });

  it('runJob swallows a handler failure and logs error', async () => {
    HANDLERS.price_refresh = vi.fn().mockRejectedValue(new Error('boom'));
    await expect(runJob('price_refresh', env)).resolves.toBe('error');
    expect(console.error).toHaveBeenCalledWith(expect.stringContaining('"status":"error"'));
  });

  it('handleScheduled dispatches every due job for a half-hour tick', async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-06-15T00:00:00Z')); // Monday, hour % 6 == 0
    try {
      const jobs = await handleScheduled(HALF_HOUR_CRON, env);
      expect(jobs).toEqual([
        'check_deletions', 'sync_cleaner', 'cleanup_statement_imports',
        'purge_expired_sessions', 'purge_dead_letters', 'price_refresh',
        'exchange_rate_sync',
      ]);
      for (const name of jobs as JobName[]) expect(HANDLERS[name]).toHaveBeenCalledTimes(1);
      expect(HANDLERS.import_market_data).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });

  it('handleScheduled dispatches one job for a daily tick', async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-06-15T03:00:00Z'));
    try {
      expect(await handleScheduled(DAILY_CRON, env)).toEqual(['database_backup']);
      expect(HANDLERS.database_backup).toHaveBeenCalledTimes(1);
    } finally {
      vi.useRealTimers();
    }
  });
});
