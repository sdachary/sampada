// Auth middleware for the app API.
//
// The auth *routes* moved to the native Rust worker (`sampada-api-rust`,
// worker/rust/sampada-worker-rs) on 2026-12-10: WebAuthn ceremonies, OTP and
// magic-link sign-in all live there now, routed at
// `sampada.vayalabs.in/api/v1/auth/*`. This file keeps the request guards
// every app router still needs: the origin guard, the session reader and the
// rate limiter.
//
// The session cookie is the contract between the two workers: the Rust worker
// issues `sampada_session`, this worker reads it and resolves the user.

import type { Context, Next } from 'hono';
import { readSessionToken, sha256Hex, type SafeUser } from './session';
import type { AppEnv } from './index';

// ---------------------------------------------------------------------------
// Middleware: origin guard (house pattern from darpan)
// ---------------------------------------------------------------------------

const SAFE_METHODS = ['GET', 'HEAD', 'OPTIONS'];

/** Origin host must be allow-listed or localhost; no Origin (curl/API) passes. */
export const originGuard = async (c: Context<AppEnv>, next: Next) => {
  if (SAFE_METHODS.includes(c.req.method)) return await next();
  const origin = c.req.header('Origin');
  if (!origin) return await next();
  const allowed = (c.env?.ALLOWED_ORIGINS ?? '').split(',').map((s) => s.trim()).filter(Boolean);
  let host: string | null = null;
  try {
    host = new URL(origin).hostname;
  } catch {
    host = null;
  }
  if (allowed.includes(origin) || host === 'localhost' || host?.endsWith('.localhost')) {
    return await next();
  }
  return c.json({ error: 'cross-origin request rejected' }, 403);
};

// ---------------------------------------------------------------------------
// Sessions (D1) — only the SHA-256 hex of the token is stored
// ---------------------------------------------------------------------------

type UserRow = {
  id: string; email: string; first_name: string | null; last_name: string | null;
  avatar_url: string | null; onboarded: number | null; theme: string | null;
  currency: string | null; timezone: string | null;
};

export function mapUserRow(row: UserRow): SafeUser {
  return {
    id: row.id,
    email: row.email,
    firstName: row.first_name,
    lastName: row.last_name,
    avatarUrl: row.avatar_url,
    onboarded: row.onboarded === null ? null : row.onboarded === 1,
    theme: row.theme,
    currency: row.currency,
    timezone: row.timezone,
  };
}

/** Resolve the SafeUser behind the session cookie, or null (missing/revoked/expired). */
export async function loadSessionUser(c: Context<AppEnv>): Promise<SafeUser | null> {
  const token = readSessionToken(c.req.header('Cookie'));
  if (!token) return null;

  const row = await c.env.DB.prepare(
    `SELECT u.id, u.email, u.first_name, u.last_name, u.avatar_url, u.onboarded,
            u.theme, u.currency, u.timezone, s.expires_at, s.revoked_at
     FROM sessions s JOIN users u ON u.id = s.user_id
     WHERE s.token = ?`,
  )
    .bind(await sha256Hex(token))
    .first<UserRow & { expires_at: string; revoked_at: string | null }>();

  if (!row || row.revoked_at || new Date(row.expires_at).getTime() <= Date.now()) return null;
  return mapUserRow(row);
}

/** Hono middleware: 401 unless a live session sets `user` on the context. */
export const requireAuth = async (c: Context<AppEnv>, next: Next) => {
  const user = await loadSessionUser(c);
  if (!user) return c.json({ error: 'unauthorized' }, 401);
  c.set('user', user);
  return await next();
};

// ---------------------------------------------------------------------------
// Rate limiting (per-isolate in-memory fixed window — darpan's house pattern)
// ---------------------------------------------------------------------------

// ponytail: per-isolate in-memory fixed window; good enough while
// single-tenant. Swap to Durable Objects / CF WAF rules on abuse.
const attempts = new Map<string, { count: number; resetAt: number }>();

function allowAttempt(key: string, limit: number, windowMs: number): boolean {
  const now = Date.now();
  const entry = attempts.get(key);
  if (!entry || now > entry.resetAt) {
    attempts.set(key, { count: 1, resetAt: now + windowMs });
    return true;
  }
  entry.count += 1;
  return entry.count <= limit;
}

/** Hono middleware: 429 after 10 requests per IP per path per minute. */
export const rateLimit = async (c: Context<AppEnv>, next: Next) => {
  const ip = c.req.raw.headers.get('cf-connecting-ip') ?? 'unknown';
  if (!allowAttempt(`${c.req.path}:${ip}`, 10, 60_000)) {
    return c.json({ error: 'too many requests' }, 429);
  }
  return await next();
};
