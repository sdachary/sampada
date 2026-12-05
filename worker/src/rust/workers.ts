// The Rust ports, running inside the Worker.
//
// The tool's bridge (`rust-anything enable`) loads the wasm-bindgen **nodejs**
// output through `createRequire`, which needs a filesystem. Cloudflare Workers
// have none, and a `.wasm` import there is a `WebAssembly.Module`, not an
// instance — so the Workers runtime gets the same Rust through the
// wasm-bindgen **bundler** output and the instantiation Cloudflare's Rust
// guide describes.
//
// One Rust source, two builds: the gate covers the Node build, this file is
// the Workers half of it, with the same guards the tool's own wrapper
// applies — a lone surrogate is refused (a Rust String cannot hold one) and
// a Rust panic keeps its code.
//
// The native modules are published on `globalThis.__rustAnything` because the
// tool's block in each unit is what rebinds the TypeScript functions, and
// that block may not grow an import: the tool's fingerprint is taken over
// the unit without the block, so an import there would make the recorded
// cases look stale and the gate would refuse them.

/* eslint-disable @typescript-eslint/no-explicit-any */

// @ts-ignore — wasm-bindgen's bundler target ships no declarations for the glue
import * as otpImports from '../../rust/otp-string-rs/web/otp_string_rs_bg.js';
import otpWasm from '../../rust/otp-string-rs/web/otp_string_rs_bg.wasm';
// @ts-ignore — as above
import * as sessionImports from '../../rust/session-string-rs/web/session_string_rs_bg.js';
import sessionWasm from '../../rust/session-string-rs/web/session_string_rs_bg.wasm';
// @ts-ignore — as above
import * as decryptImports from '../../rust/decrypt-string-rs/web/decrypt_string_rs_bg.js';
import decryptWasm from '../../rust/decrypt-string-rs/web/decrypt_string_rs_bg.wasm';

export type RustAnythingSession = {
  sha256Hex: (input: string) => Promise<string>;
  sessionCookieFlags: (url: string | undefined | null) => string;
  readSessionToken: (cookieHeader: string | undefined | null) => string | null;
};

export type RustAnythingOtp = {
  otpHash: (email: string, code: string) => Promise<string>;
};

export type RustAnythingCrypto = {
  decryptString: (payload: string, keyBytes: Uint8Array) => Promise<string>;
};

export type RustAnythingNative = {
  session?: RustAnythingSession;
  otp?: RustAnythingOtp;
  crypto?: RustAnythingCrypto;
};

declare global {
  // eslint-disable-next-line no-var
  var __rustAnything: RustAnythingNative | undefined;
}

type AnyFn = (...args: any[]) => any;

// The tool's own wrapper keeps the JS error classes, marks a panic, and
// refuses a lone surrogate. The Workers half has to do the same, or the two
// runtimes would answer differently.
const JS_ERRORS = /^(TypeError|RangeError|SyntaxError|ReferenceError|URIError|EvalError): ([\s\S]*)$/;

const jsError = (e: any): any => {
  const message = typeof e?.message === 'string' ? e.message : '';
  const typed = JS_ERRORS.exec(message);
  if (typed) return new (globalThis as any)[typed[1]](typed[2]);
  if (/Expected$/.test(e?.code)) return Object.assign(new TypeError(message), { code: e.code });
  if (message.startsWith('Rust panic:')) e.code = 'RUST_PANIC';
  return e;
};

// `String.prototype.isWellFormed` is ES2024, but it is a runtime method
// (V8 in Node and in workerd both have it) and the library is ES2022 here.
const illFormed = (v: any): boolean =>
  typeof v === 'string'
    ? !(v as any).isWellFormed()
    : Array.isArray(v) && v.some(illFormed);

/** The tool's guard: refuse a lone surrogate, keep the error class. */
const guarded = (name: string, fn: AnyFn, strings: number[], isAsync: boolean): AnyFn => {
  const check = (args: any[]) => {
    for (const i of strings) {
      if (illFormed(args[i])) {
        throw new TypeError(
          `argument ${i + 1} of ${name} has a lone surrogate, which a Rust String cannot hold`,
        );
      }
    }
  };
  return isAsync
    ? async (...args: any[]) => {
        check(args);
        try {
          return await fn(...args);
        } catch (e) {
          throw jsError(e);
        }
      }
    : (...args: any[]) => {
        check(args);
        try {
          return fn(...args);
        } catch (e) {
          throw jsError(e);
        }
      };
};

/**
 * A `.wasm` import in Workers is a `WebAssembly.Module`, not an instance —
 * Cloudflare hands it over compiled, for performance and safety. The glue
 * expects to be given the instance's exports.
 */
const instantiate = (glue: any, module: WebAssembly.Module, importModule: string): any => {
  const instance = new WebAssembly.Instance(module, { [importModule]: glue });
  glue.__wbg_set_wasm(instance.exports);
  (instance.exports as any).__wbindgen_start();
  // The glue's own functions, not the raw wasm exports: they are what
  // marshal a JavaScript string into the wasm's memory.
  return glue;
};

// Node has its own path to the same Rust (the tool's bridge), and the test
// run has no wasm at all. Neither is worth a warning; the Workers runtime is.
const isNode = typeof process !== 'undefined' && process.release?.name === 'node';

const load = <T>(name: string, build: () => T): T | undefined => {
  try {
    return build();
  } catch (e) {
    if (!isNode) {
      console.warn(
        `rust-anything: the ${name} wasm did not load here; the TypeScript original is used instead.`,
        e,
      );
    }
    return undefined;
  }
};

const otpNative = load('otp-string-rs', () =>
  instantiate(otpImports, otpWasm, './otp_string_rs_bg.js'),
);
const sessionNative = load('session-string-rs', () =>
  instantiate(sessionImports, sessionWasm, './session_string_rs_bg.js'),
);
const decryptNative = load('decrypt-string-rs', () =>
  instantiate(decryptImports, decryptWasm, './decrypt_string_rs_bg.js'),
);

// The positive signal, once per isolate: a deploy that silently fell back to
// TypeScript would look exactly like a deploy that runs the Rust, so the tail
// log has to say which one happened.
const loaded = [
  ['otp-string-rs', otpNative],
  ['session-string-rs', sessionNative],
  ['decrypt-string-rs', decryptNative],
]
  .filter(([, native]) => native)
  .map(([name]) => name);
if (loaded.length) {
  console.log(`rust-anything: the Workers wasm is loaded (${loaded.join(', ')})`);
}

globalThis.__rustAnything = {
  otp: otpNative && {
    otpHash: guarded('otpHash', otpNative.otpHash, [0, 1], true),
  },
  session: sessionNative && {
    sha256Hex: guarded('sha256Hex', sessionNative.sha256Hex, [0], true),
    sessionCookieFlags: guarded('sessionCookieFlags', sessionNative.sessionCookieFlags, [0], false),
    // The Rust side answers with JSON text (the value is `string | null`, and
    // JSON has no `undefined`).
    readSessionToken: guarded(
      'readSessionToken',
      (cookieHeader: string | undefined | null) =>
        JSON.parse(sessionNative.readSessionToken(cookieHeader)),
      [0],
      false,
    ),
  },
  crypto: decryptNative && {
    // The key travels as JSON text: the tool's codec writes bytes as
    // `{"$bytes": [...]}`.
    decryptString: guarded(
      'decryptString',
      (payload: string, keyBytes: Uint8Array) =>
        decryptNative.decryptString(payload, JSON.stringify({ $bytes: Array.from(keyBytes) })),
      [0],
      true,
    ),
  },
};
