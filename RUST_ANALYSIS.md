# Sampada — Rust Migration Analysis (2026-12-02)

## Architecture Summary

| Component | Stack | Deployment | LOC | Rust Path |
|-----------|-------|-----------|-----|-----------|
| **worker/** | TypeScript (Hono, WebAuthn) | Cloudflare Worker (`sampada-api-production`) | 7,481 (47 files) | `wasm-bindgen` → `worker-rs` |
| **frontend/** | React 19 + Vite | Cloudflare Pages | 10,236 (25 files) | `napi-rs`/WASM for calc-heavy parts |
| **rebalance engine** | TypeScript | Browser (client-side) | 746 | `wasm-bindgen` (keep in source per tool) |

Data: D1 (SQLite), R2 (statements/backups), WebAuthn passkeys, magic links, OTP.

---

## rust-anything Analyze Results

### Worker (`worker/`) — 5 ready units, 0 blocked

| # | Unit | Lines | Priority | Readiness | Bridge | Tests |
|---|------|-------|----------|-----------|--------|-------|
| 1 | `src/crypto.ts` | 69 | 74 | 83 | wasm-bindgen | ✅ 1 test file |
| 2 | `src/session.ts` | 49 | 71 | 83 | wasm-bindgen | ✅ 1 test file |
| 3 | `src/push.ts` | 156 | 68 | 79 | wasm-bindgen | ✅ 1 test file |
| 4 | `src/otp.ts` | 13 | — | 99 | wasm-bindgen | ✅ |
| 5 | `src/index.ts` | 112 | — | 98 | wasm-bindgen | ✅ |

Caution units: `src/auth.ts` (767 lines, readiness 28 — date parsing), `src/jobs/` (887 lines, readiness 18 — date parsing), `src/api/` (5,400 lines, readiness 0 — too large/stateful).

### Frontend (`frontend/`) — 2 ready units, 9 "keep in source"

| Unit | Lines | Priority | Readiness | Bridge | Note |
|------|-------|----------|-----------|--------|------|
| `functions/[[path]].js` | 78 | 71 | 92 | napi-rs | Pages proxy — I/O-bound |
| `public/` | 154 | — | 82 | napi-rs | Static assets |
| `src/lib/rebalance/` | 746 | — | 61 | keep | Client-side calc — dynamic typing risk |

---

## Recommended Migration Order (Low → High Effort)

### Phase 1: Quick Wins (worker leaf units) — 1–2 weeks each

| # | Unit | Why | Rust Crates |
|---|------|-----|-------------|
| **1** | **`crypto.ts`** ✅ **START HERE** | Self-contained AES-GCM + base64/hex, 5 tests, no I/O | `aes-gcm`, `base64`, `hex`, `getrandom` |
| 2 | `otp.ts` | 13 lines, readiness 99, TOTP/OTP logic | `totp-rs` / `hmac` |
| 3 | `session.ts` | Cookie/session encode-decode, readiness 83 | `base64`, `serde_json` |
| 4 | `push.ts` | Web Push payload signing (156 lines, async-heavy) | `web-push` (Rust crate) |

### Phase 2: Core Worker (medium effort) — 3–6 weeks

| # | Unit | Why | Rust Crates |
|---|------|-----|-------------|
| 5 | `index.ts` → `workers-rs` router | Hono → axum/workers-rs, cold start 85ms→9ms | `worker`, `axum` |
| 6 | `auth.ts` → WebAuthn | `@simplewebauthn/server` → `webauthn-rs` (readiness 28 — date parsing risk) | `webauthn-rs` |

### Phase 3: Complex / Deferred

| Unit | Why deferred |
|------|--------------|
| `src/api/` (5,400 lines) | Too large, stateful, D1/R2 bindings — port individual hot endpoints only after front door |
| `src/jobs/` (887 lines) | Date parsing risk (V8 vs Rust) |
| `frontend/src/lib/rebalance/` (746 lines) | Tool says "keep" (dynamic typing 15) — but client-side CPU-bound; consider WASM later with `serde_json::Value` |

---

## Key Technical Notes

1. **Worker is Cloudflare Workers** — rust-anything's `wasm-bindgen` bridge works for Node/browser tests, but production deployment needs `workers-rs` (WASM) or a full axum rewrite. The `wasm-bindgen` port gives verified behavior; `worker-rs` is the deploy path.

2. **crypto.ts is the ideal first port** — pure computation (AES-GCM + encoding), no I/O, 5 thorough tests including UTF-8 Devanagari and tamper detection. This is a real CPU-bound unit where Rust's `aes-gcm` will be **faster** than JS WebCrypto through the bridge.

3. **auth.ts has date-parsing risk** — V8's `Date.parse` accepts formats no Rust crate matches exactly. Port with `record --pin-clock` and test real date strings.

4. **Frontend rebalance engine is client-side CPU-bound** but marked "keep" due to dynamic typing. If ported, use `serde_json::Value` for the dynamic shapes and `wasm-bindgen` for browser.

---

## Where it actually landed (corrected 2026-12-04)

`worker/rust/audit.jsonl` is the tool's own record and the source of truth for every port status:

| Unit | Gate | Enabled? |
|------|------|----------|
| `decrypt-string-rs` (src/crypto.ts) | ✅ 19/19 → `go` 21/21 matched → `enable` 2026-12-03T18:25:53Z | **yes — the only one** |
| `encrypt-string-rs` (src/crypto.ts) | — **never gated** (manual port) | no |
| `otp-rs` (src/otp.ts) | ❌ 12/14 then 9/14 (`fmt`,`clippy`,`cargo test`,`build`,`behavior`) | no |
| `session-rs` (src/session.ts) | ❌ 12/14 then 15/17 (`ported`,`behavior`) | no |

Two facts that are not visible from the port table:

- **None of it is committed.** `worker/rust/` is untracked and *not* gitignored; the 6 bridge lines
  in `worker/src/crypto.ts` are uncommitted. `main` carries zero Rust. The bridge was already wiped
  once by a `git reset --hard` and restored with `rust-anything enable`.
- **None of it is deployable.** The bridge is a Node `createRequire` hook on
  `worker/rust/<unit>/index.cjs`. `worker/wrangler.toml` has no WASM module rule, no rust binding,
  and `worker/rust/**` is not in the bundle. Note 1 below is the whole story: the wasm-bindgen path
  buys *verified behaviour*, not production.

## Next Action

✅ `decryptString` ported and switched on via rust-anything: 21/21 cases match, 3.6x faster as called by callers, all 7 original vitest tests pass. Gate passed.

**What is left is two decisions, not a port:**
1. **Commit a checkpoint** of the ported crates + the bridge block (no deploy, no Workers-runtime
   change) so the track is not one `git clean -fd` from gone.
2. **Re-gate or drop `otp.ts` and `session.ts`.** Both failed on `ported`/`behavior` — a porting
   bug, not a formatting nit. Re-gate them, or move the effort to Phase 2 (`index.ts` → workers-rs).
   `push.ts` may stay in TypeScript.

Jira tracking: **KAN-99** (sampada Worker TS→Rust, leaf units) — In Progress. **KAN-89** (sampada
*full* Worker port, worker-rs + D1 + R2) — Idea, reopened 2026-12-04. **KAN-100 is not a sampada
ticket** — it is *narad observer: PyO3 incremental port*; earlier revisions of this document named
it as the sampada full-port ticket. **KAN-98** (chitragupta Worker) was the agreed predecessor gate:
it never moved, and sampada's leaf units were gated anyway on 2026-12-02, so treat it as nominal.
