import { describe, expect, it } from 'vitest';
import { app } from './index';
import { clearSessionCookieHeader, randomToken, readSessionToken, sessionCookieFlags, sha256Hex } from './session';
import { generateOtpCode, otpExpired, otpHash } from './otp';

describe('session primitives', () => {
  it('hashes deterministically and never equals the raw token', async () => {
    expect(await sha256Hex('sampada')).toBe(await sha256Hex('sampada'));
    expect(await sha256Hex('sampada')).not.toBe('sampada');
  });

  // Golden digests, not a comparison of two calls. Comparing a call to
  // itself passes even when the digest is wrong — which is how a broken Rust
  // port reached a green test suite. These are the NIST SHA-256 vectors: the
  // TypeScript original and the Rust port must both produce them.
  it('produces the SHA-256 of the input', async () => {
    expect(await sha256Hex('')).toBe('e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855');
    expect(await sha256Hex('abc')).toBe('ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad');
    expect(await sha256Hex('sampada')).toBe('3387501800a900f92dc65b660f5be4a6992b2b6274d367d439b3c5730b4bf3f5');
  });

  it('issues 43-char base64url tokens', () => {
    expect(randomToken()).toMatch(/^[A-Za-z0-9_-]{43}$/);
  });

  it('marks cookies Secure on https and plain on http+localhost', () => {
    expect(sessionCookieFlags('https://sampada.vayalabs.in')).toContain('Secure');
    expect(sessionCookieFlags('http://localhost:8787')).not.toContain('Secure');
    expect(sessionCookieFlags('https://sampada.vayalabs.in')).toContain('HttpOnly');
  });

  it('parses the session cookie and builds the clearing header', () => {
    expect(readSessionToken('foo=bar; sampada_session=tok123')).toBe('tok123');
    expect(readSessionToken('foo=bar')).toBeNull();
    expect(readSessionToken(null)).toBeNull();
    expect(clearSessionCookieHeader()).toContain('Max-Age=0');
  });
});

describe('email OTP primitives', () => {
  it('generates six-digit codes, zero-padded', () => {
    expect(generateOtpCode(new Uint32Array([42]))).toBe('000042');
    expect(generateOtpCode(new Uint32Array([999999]))).toBe('999999');
    expect(generateOtpCode()).toMatch(/^\d{6}$/);
  });

  it('hashes codes with the email as salt', async () => {
    expect(await otpHash('A@B.com', '123456')).toBe(await otpHash('a@b.com', '123456'));
    expect(await otpHash('a@b.com', '123456')).not.toBe(await otpHash('c@d.com', '123456'));
    expect(await otpHash('a@b.com', '123456')).not.toBe('123456');
  });

  // The golden digest of `sha256('a@b.com:123456')` — the email trimmed and
  // lowercased first. A port that skipped either step hashes the raw email
  // instead (0ff3d2a2…) and this fails.
  it('hashes the trimmed, lowercased email with the code', async () => {
    expect(await otpHash('a@b.com', '123456')).toBe('1b4cc4464f6bcd5bc5d33c4d7ed0dd6b9149d238ec471f7d55eb2ae6a8c83e8a');
    expect(await otpHash('  A@B.COM  ', '123456')).toBe('1b4cc4464f6bcd5bc5d33c4d7ed0dd6b9149d238ec471f7d55eb2ae6a8c83e8a');
  });

  it('expires OTPs at the deadline', () => {
    const future = new Date(Date.now() + 60_000).toISOString();
    const past = new Date(Date.now() - 60_000).toISOString();
    expect(otpExpired(future)).toBe(false);
    expect(otpExpired(past)).toBe(true);
  });
});

describe('auth routes', () => {
  it('GET /api/v1/auth/verify returns 401 {valid:false} without a cookie (no DB needed)', async () => {
    const res = await app.request('/api/v1/auth/verify');
    expect(res.status).toBe(401);
    expect(await res.json()).toEqual({ valid: false });
  });

  it('rejects cross-origin POSTs with a 403 (origin guard)', async () => {
    const res = await app.request('/api/v1/auth/login/begin', {
      method: 'POST',
      headers: { Origin: 'https://evil.example.com', 'Content-Type': 'application/json' },
      body: JSON.stringify({ email: 'x@y.com' }),
    });
    expect(res.status).toBe(403);
  });

  it('GET /up still answers 200', async () => {
    const res = await app.request('/up');
    expect(res.status).toBe(200);
  });
});

describe('DPDP 18+ attestation gate', () => {
  it('rejects register/begin without adultAttested before any DB access', async () => {
    const res = await app.request('/api/v1/auth/register/begin', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ email: 'a@b.com' }),
    });
    expect(res.status).toBe(400);
    expect(await res.json()).toEqual({ error: '18+ attestation required' });
  });

  it('origin guard still runs before the attestation gate', async () => {
    const res = await app.request('/api/v1/auth/register/begin', {
      method: 'POST',
      headers: { Origin: 'https://evil.example.com', 'Content-Type': 'application/json' },
      body: JSON.stringify({ email: 'a@b.com', adultAttested: true }),
    });
    expect(res.status).toBe(403);
  });
});

describe('legal pages', () => {
  it('serves the privacy policy at /privacy', async () => {
    const res = await app.request('/privacy');
    expect(res.status).toBe(200);
    expect(res.headers.get('content-type')).toContain('text/html');
    const html = await res.text();
    expect(html).toContain('Sampada');
    expect(html).toContain('grievance@acharylab.app');
  });

  it('serves the terms at /terms', async () => {
    const res = await app.request('/terms');
    expect(res.status).toBe(200);
    expect(await res.text()).toContain('Terms of Service');
  });
});

describe('A8 magic-link guards', () => {
  it('fails closed in production when Turnstile is not configured', async () => {
    const req = new Request('http://localhost/api/v1/auth/magic-link/request', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ email: 'a@b.com' }),
    });
    const res = await app.fetch(req, { ENVIRONMENT: 'production' } as never);
    expect(res.status).toBe(403);
    expect(await res.json()).toEqual({ error: 'bot check failed' });
  });

  it('rejects a verify call with no token before touching D1', async () => {
    const res = await app.request('/api/v1/auth/magic-link/verify', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({}),
    });
    expect(res.status).toBe(400);
    expect(await res.json()).toEqual({ error: 'token required' });
  });

  it('origin guard covers the new request route', async () => {
    const res = await app.request('/api/v1/auth/magic-link/request', {
      method: 'POST',
      headers: { Origin: 'https://evil.example.com', 'Content-Type': 'application/json' },
      body: JSON.stringify({ email: 'a@b.com' }),
    });
    expect(res.status).toBe(403);
  });
});

describe('A8 D1 latency probe', () => {
  it('rejects unauthenticated probes without touching D1', async () => {
    const res = await app.request('/api/v1/probe/d1');
    expect(res.status).toBe(401);
    expect(await res.json()).toEqual({ error: 'unauthorized' });
  });

  it('rejects a wrong bearer token', async () => {
    const res = await app.request('/api/v1/probe/d1', {
      headers: { Authorization: 'Bearer wrong' },
    }, { D1_PROBE_TOKEN: 'expected' } as never);
    expect(res.status).toBe(401);
  });
});
