// >>> rust-anything: session-string-rs is on. `rust-anything disable ../rust/session-string-rs` removes this block.
// The catch falls back to the Workers wasm on `globalThis.__rustAnything`: the
// nodejs glue reads the .wasm off the disk, and Cloudflare Workers have no
// filesystem. `rust-anything enable` rewrites this block — put the fallback back.
// @ts-ignore
const __rustAnything_session_string_rs = ((p) => p && p.env.RUST_ANYTHING_MODE !== 'old' && p.env.RUST_ANYTHING_UNIT_SESSION_STRING !== 'original' && (() => { try { const m = p.getBuiltinModule('node:module'); const at = p.getBuiltinModule('node:path').join(import.meta.dirname, "../rust/session-string-rs/index.cjs"); return m.createRequire(at)(at) } catch (e) { if (p.env.RUST_ANYTHING_MODE === 'new') throw e; return globalThis.__rustAnything?.session } })())(globalThis.process)
// @ts-ignore
if (__rustAnything_session_string_rs) { sha256Hex = __rustAnything_session_string_rs.sha256Hex; sessionCookieFlags = __rustAnything_session_string_rs.sessionCookieFlags; readSessionToken = __rustAnything_session_string_rs.readSessionToken }
// <<< rust-anything: session-string-rs
// Session model: opaque 32-byte random token in an HttpOnly cookie; only the
// SHA-256 hex of the token is stored in D1 (`sessions.token`, TEXT UNIQUE).

export const SESSION_COOKIE = 'sampada_session';
export const SESSION_TTL_SECONDS = 60 * 60 * 24 * 30; // 30 days

export type SafeUser = {
  id: string;
  email: string;
  firstName: string | null;
  lastName: string | null;
  avatarUrl: string | null;
  onboarded: boolean | null;
  theme: string | null;
  currency: string | null;
  timezone: string | null;
};

export function randomToken(): string {
  const bytes = new Uint8Array(32);
  crypto.getRandomValues(bytes);
  let out = '';
  for (const b of bytes) out += String.fromCharCode(b);
  return btoa(out).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

export async function sha256Hex(input: string): Promise<string> {
  const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(input));
  return Array.from(new Uint8Array(digest))
    .map((b) => b.toString(16).padStart(2, '0'))
    .join('');
}

/** Cookie attributes. `Secure` is skipped for http+localhost so local dev works. */
export function sessionCookieFlags(url: string | undefined | null): string {
  let secure = true;
  try {
    secure = new URL(url || '').protocol !== 'http:' || !/(^|\.)localhost$/.test(new URL(url || '').hostname);
  } catch {
    // Unparseable URL — default to requiring Secure.
  }
  return `HttpOnly; Path=/; SameSite=Lax; Max-Age=${SESSION_TTL_SECONDS}${secure ? '; Secure' : ''}`;
}

export function sessionCookieHeader(token: string, url: string | undefined | null): string {
  return `${SESSION_COOKIE}=${token}; ${sessionCookieFlags(url)}`;
}

export function clearSessionCookieHeader(): string {
  return `${SESSION_COOKIE}=; HttpOnly; Path=/; SameSite=Lax; Max-Age=0`;
}

export function readSessionToken(cookieHeader: string | undefined | null): string | null {
  if (!cookieHeader) return null;
  for (const part of cookieHeader.split(';')) {
    const idx = part.indexOf('=');
    if (idx === -1) continue;
    if (part.slice(0, idx).trim() === SESSION_COOKIE) return part.slice(idx + 1).trim();
  }
  return null;
}
