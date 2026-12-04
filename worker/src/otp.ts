// >>> rust-anything: otp-string-rs is on. `rust-anything disable ../rust/otp-string-rs` removes this block.
// The catch falls back to the Workers wasm on `globalThis.__rustAnything`: the
// nodejs glue reads the .wasm off the disk, and Cloudflare Workers have no
// filesystem. `rust-anything enable` rewrites this block — put the fallback back.
// @ts-ignore
const __rustAnything_otp_string_rs = ((p) => p && p.env.RUST_ANYTHING_MODE !== 'old' && p.env.RUST_ANYTHING_UNIT_OTP_STRING !== 'original' && (() => { try { const m = p.getBuiltinModule('node:module'); const at = p.getBuiltinModule('node:path').join(import.meta.dirname, "../rust/otp-string-rs/index.cjs"); return m.createRequire(at)(at) } catch (e) { if (p.env.RUST_ANYTHING_MODE === 'new') throw e; return globalThis.__rustAnything?.otp } })())(globalThis.process)
// @ts-ignore
if (__rustAnything_otp_string_rs) { otpHash = __rustAnything_otp_string_rs.otpHash }
// <<< rust-anything: otp-string-rs
import { sha256Hex } from './session';

// Email OTP primitives. The raw code never reaches D1 or logs.
export const OTP_TTL_MS = 10 * 60 * 1000;
export const OTP_MAX_ATTEMPTS = 5;

export function generateOtpCode(bytes?: Uint32Array): string {
  const value = bytes ? bytes[0] : crypto.getRandomValues(new Uint32Array(1))[0];
  return String(value % 1_000_000).padStart(6, '0');
}

export function otpHash(email: string, code: string): Promise<string> {
  return sha256Hex(`${email.trim().toLowerCase()}:${code}`);
}

export function otpExpired(expiresAt: string, now = Date.now()): boolean {
  return new Date(expiresAt).getTime() <= now;
}
