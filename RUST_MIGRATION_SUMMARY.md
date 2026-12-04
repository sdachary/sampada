# Sampada Rust Migration — Status Summary

> **Corrected 2026-12-04, twice.** The original title said "Final Summary (2026-12-02)" and the
> tables below said "✅ Completed" for four ports. `worker/rust/audit.jsonl` — the tool's own record —
> says otherwise. The first correction (2026-12-04, morning) found **one** of the four gated and
> enabled, two failed their gate and one was never gated. The second correction (2026-12-04, evening)
> records what the track looks like now that the two failed leaf ports were re-gated, switched on and
> **committed**. The corrections are listed in "What changed" at the bottom, and the audit trail is the
> source of truth for every port status below.

## Port status (from the audit trail)

### Rust Ports Implemented

| Port | Functions | Speedup | Status | Evidence (`worker/rust/audit.jsonl`) |
|------|-----------|---------|--------|------------------------------------|
| `decrypt-string-rs` | `decryptString` (src/crypto.ts:52) | **3.6x faster** | ✅ **Switched on, committed** | gate 19/19 → `enable` 2026-12-03T18:25:53Z → re-gated 19/19 2026-12-04T14:56:20Z |
| `otp-string-rs` | `otpHash` (src/otp.ts:12) | 1.1x faster | ✅ **Switched on, committed** | gate 19/19, **247/247** cases → `enable` 2026-12-04T14:37:34Z |
| `session-string-rs` | `sha256Hex`, `sessionCookieFlags`, `readSessionToken` (src/session.ts) | **2.7x** faster (mean) | ✅ **Switched on, committed** | gate 19/19, **713/713** cases → `enable` 2026-12-04T14:37:39Z |
| `encrypt-string-rs` | `encryptString` (src/crypto.ts:41) | — | ⚠️ **Manual port, never gated — kept out of git** | no gate entry at all; "encrypt→decrypt matches original" is a hand check, not a tool gate |

**Three of the four units now run their Rust code, and every one of them is committed.** The fourth
was written by hand and has never passed a gate, so `worker/rust/.gitignore` keeps it out of git
history: *a port no gate has checked must not enter history*.

### What stayed in TypeScript, and why

Not every export moved. The tool records the reason for each in the crate's `rust-anything.json`:

| Export | Why it stayed |
|--------|---------------|
| `generateOtpCode` | **Non-deterministic.** Its only caller passes no arguments, so it takes the random branch; a gate cannot replay a random code. |
| `otpExpired` | Needs **V8's legacy date parser**. `new Date("ékey_name-1")` parses to Jan 1 2001 in V8 and to Invalid Date in any Rust date crate; a port would mean reimplementing `dateparser.cc`. Porting it would have reproduced the exact "never expires" bug the old port had, with a gate that could not see it. |
| `randomToken` | **Non-deterministic** — `crypto.getRandomValues`. |
| `sessionCookieHeader` | A wrapper; it already reaches the ported `sessionCookieFlags`. |
| `clearSessionCookieHeader` | A constant string — nothing to port. |

### KAN Jira Task Tracking

| Task | Status | Notes |
|------|--------|-------|
| **KAN-97** | 🟡 In Progress | mcp-hub Python→Rust (PyO3 ports + axum front door) — child ports done, umbrella still open |
| **KAN-98** | 💡 Idea | chitragupta Worker TS→Rust — the ordering gate. **It never moved, and sampada was worked anyway** (2026-12-02), so it is a nominal gate, not a real one |
| **KAN-99** | 🟡 In Progress | sampada Worker TS→Rust (worker-rs/axum) — the live parent. **Phase 1 is done**: KAN-170 |
| **KAN-170** | ✅ Done | Subtask of KAN-99 — *Phase 1: the leaf units*. `otp-string-rs` and `session-string-rs` gated, switched on and committed |
| **KAN-85** | ✅ Closed | duplicate of KAN-99 (identical one-line description) |
| **KAN-89** | ✅ Closed | duplicate of KAN-99 — same subject ("full Worker port"). Closed with a pointer, not as done: **the Rust port is not finished** |
| **KAN-103** | ✅ Closed | duplicate of KAN-89 |
| ~~KAN-100~~ | — | **narad** observer: PyO3 incremental port. It was never a sampada ticket |

### Performance Results

| Function | Speedup | Key Detail |
|----------|---------|------------|
| `decryptString` | **3.6x faster** | Bench: call-included; 21/21 cases match; gate passed 19/19 |
| `sha256Hex` | **7.7x faster** | 25.6 µs → 3.3 µs; 234 recorded cases match |
| `sessionCookieFlags` | **9.5x faster** | 8.5 µs → 887 ns; 243 recorded cases match |
| `readSessionToken` | 3.7x **slower** | 177 ns → 662 ns — a wasm call for a string slice costs more than the slice. Honest number, unchanged port |
| `otpHash` | 1.1x faster | 2.4 µs → 2.1 µs; 247 recorded cases match |
| `encryptString` | No benchmark | Manual port; encrypt→decrypt matches original behavior — **a hand check, no gate entry** |

### Files Modified/Created

| Path | Action | Committed? |
|------|--------|-----------|
| `worker/src/crypto.ts` | rust-anything bridge block (decryptString switched on) | ✅ `3f2ae41` |
| `worker/src/otp.ts` | rust-anything bridge block (`otpHash` switched on) | ✅ `3f2ae41` |
| `worker/src/session.ts` | rust-anything bridge block (three functions switched on) | ✅ `3f2ae41` |
| `worker/rust/decrypt-string-rs/` | Rust port crate (gate-passed, switched on) | ✅ `3f2ae41` |
| `worker/rust/otp-string-rs/` | Rust port crate (gate-passed, switched on) | ✅ `3f2ae41` |
| `worker/rust/session-string-rs/` | Rust port crate (gate-passed, switched on) | ✅ `3f2ae41` |
| `worker/rust/audit.jsonl` | **The tool's own audit trail — the source of truth for every status in this document** | ✅ `3f2ae41` |
| `worker/rust/.gitignore` | Keeps the never-gated `encrypt-string-rs/` out of git history | ✅ `3f2ae41` |
| `worker/rust/encrypt-string-rs/` | Rust port crate (manual, un-gated) | ❌ **deliberately not committed** |
| `RUST_ANALYSIS.md` | Full migration analysis document | ✅ `3f2ae41` |

> `pkg/` (the wasm) is gitignored per crate, so a **fresh clone must run `rust-anything build`** in a
> crate before its bridge is live. Until then the block falls back to TypeScript silently.

> There is **no** `rust_migration_progress.json` in this repo. An earlier revision of this file
> referenced it twice; it never existed.

### State on disk (measured 2026-12-04, evening)

- **`main` carries the Rust track.** 53 Rust files are on `main` (`3f2ae41`): the three gated crates,
  the bridge blocks in three source files, and the audit trail. A **fresh clone** of `main` builds all
  three crates and matches every recorded case (247/247, 713/713, 21/21) — the track is no longer one
  `git clean -fd` from gone.
- **Still nothing is deployable.** The bridge loads `worker/rust/<unit>/index.cjs` through
  `createRequire` from `import.meta.dirname` — a Node-side verification hook. `worker/wrangler.toml`
  has no WASM module rule, no rust binding, and `worker/rust/**` is not part of the bundle. The live
  Worker is 100% TypeScript; `wrangler deploy --dry-run` shows the bundle growing by **1.2 KiB** — the
  block, not the wasm. Shipping needs `workers-rs` (WASM) or a full axum rewrite.
- **The Rust gate is manual; CI does not run it.** Measured, not guessed: breaking the Rust
  `sha256_hex` (one byte appended to the digest input) leaves all **95** worker vitest tests **green**,
  because `auth.test.ts` compares two calls to *each other* rather than to a golden digest — while
  `rust-anything gate` fails it (479/713). The Rust `decryptString` *is* pinned by vitest, because
  `crypto.test.ts` round-trips TypeScript-encrypted payloads through it and a broken decrypt fails the
  test. A Rust job in CI would close this.

## 📋 Phase 1 Status (Low → High Effort)

| Unit | Lines | Readiness | Port Status | Notes |
|------|-------|-----------|-------------|-------|
| `crypto.ts decryptString` | — | — | ✅ **Done** | 3.6x faster, switched on (gate 19/19, 21/21 matched), committed |
| `otp.ts` (`otpHash`) | 13 | 99 | ✅ **Done** | gate 19/19, 247/247 matched, switched on; `generateOtpCode` and `otpExpired` stay in TS (see above) |
| `session.ts` (3 of 6 exports) | 49 | 83 | ✅ **Done** | gate 19/19, 713/713 matched, switched on; the other three stay in TS |
| `crypto.ts encryptString` | — | — | ⚠️ Manual | ported by hand, **never gated** — no gate entry in the audit log, and kept out of git |
| `push.ts` | 156 | 79 | ⚠️ Caution | Heavy WebCrypto deps; may remain in TS |
| `index.ts` | 112 | 98 | 📋 Phase 2 | Hono → workers-rs router, cold start 85ms→9ms |

## 🎯 Key Technical Notes

1. **Worker is Cloudflare Workers** — rust-anything's `wasm-bindgen` bridge works for Node/browser tests; production needs `workers-rs` (WASM) or axum rewrite. The `wasm-bindgen` port gives verified behavior; `worker-rs` is the deploy path.

2. **`crypto.ts decryptString` is the standout port** — pure AES-GCM computation, no I/O, 5 thorough tests including UTF-8 Devanagari and tamper detection. Rust's `aes-gcm` is **faster** than JS WebCrypto through the bridge. This is the only unit where Rust actually improves performance by a wide margin.

3. **Gate mechanism** — rust-anything records input/output cases, builds Rust port, gates against them, then switches the port "on" in the source file. Same pattern used for mcp-hub ports successfully.

4. **Frontend rebalance engine** — tool marked "keep" (dynamic typing risk, 15). If ported, use `serde_json::Value` for dynamic shapes and `wasm-bindgen` for browser.

5. **The OTP and session units are only partly deterministic.** `generateOtpCode` and `randomToken` use `crypto.getRandomValues` and stay in TypeScript; `otpExpired` needs V8's legacy date parser and stays too. The gate cannot replay a random value, and a date parser that differs from V8's would reproduce the "never expires" bug the old port had.

6. **Two JS details that are not Rust's defaults, both caught by the gate.** `String.prototype.trim` removes U+FEFF and keeps U+0085 (Rust's `char::is_whitespace` is the other way round), and `toLowerCase` applies the Final_Sigma condition (`Σ` → `ς`; Rust's per-character `char::to_lowercase` gives `σ`). Also: a wasm `Option<String>` reaches JS as `undefined`, not `null`, so `readSessionToken` returns a `serde_json::Value` and crosses the tool's JSON wire as `null`.

7. **Task ordering** — the agreed sequence was "KAN-98 (chitragupta Worker) before sampada". **It was not honoured**: KAN-98 is still in Idea while sampada's leaf units were gated on 2026-12-02. Treat KAN-98 as a nominal gate, not a dependency that held.

## 📊 Migration Priority Order

### Phase 1 (done, except `encryptString` and `push.ts`)
1. ✅ `decryptString` — 3.6x faster, switched on, committed
2. ✅ `otpHash` — gate 19/19, 247/247, switched on, committed
3. ✅ `sha256Hex` / `sessionCookieFlags` / `readSessionToken` — gate 19/19, 713/713, switched on, committed
4. ⚠️ `encryptString` — manual port, never gated, kept out of git
5. ⚠️ `push.ts` — 156 lines, WebCrypto dependent; may remain in TS

### Phase 2 (Medium Effort; nominal gate KAN-98 never moved)
6. `index.ts` → `workers-rs` — 112 lines, readiness 98 — Hono → axum/workers-rs router, cold start 85ms → 9ms
   - Would wire all 36+ API route modules through Rust front door

### Phase 3 (Complex / Deferred)
7. `src/api/` (5,400 lines) — port individual hot endpoints after front door
8. `src/jobs/` (887 lines) — date parsing risk (V8 vs Rust)
9. Frontend rebalance engine (746 lines) — client-side CPU-bound; consider WASM later

## 🏁 Status (2026-12-04, evening)

**Enabled and committed:** three units — `decryptString` (3.6x faster, 21/21), `otpHash` (247/247)
and `sha256Hex` / `sessionCookieFlags` / `readSessionToken` (713/713). Each was committed only after
its gate passed. PR #192 → `3f2ae41`; PR #193 → `cd62e04` (the CI-gap finding).

**On disk, not running and not committed:** `encryptString` — a manual port that has never passed a
gate, kept out of git by `worker/rust/.gitignore`.

**Still not deployable.** The bridge is a Node hook; the deployed Worker is 100% TypeScript. The
wasm-bindgen path buys **verified behaviour, not production**.

**In Jira:** KAN-99 (the parent, In Progress) → KAN-170 (Phase 1, **Done**); KAN-85, KAN-89 and
KAN-103 closed as duplicates; KAN-98 is the chitragupta gate that never moved.

**Next:** Phase 2, not another leaf port. (1) Make the bridge deployable — `worker/wrangler.toml` needs
a WASM module rule, or move to `workers-rs`/axum. (2) Add a Rust job to CI, so the gate is not the
only thing standing between a broken digest and `main`. (3) `push.ts` may stay in TypeScript;
`auth.ts` (readiness 28) and `src/jobs/` (readiness 18) are next and both carry V8 date-parsing risk.

---

## What changed on 2026-12-04

The revision dated 2026-12-02 was wrong in five ways, all corrected above:

1. **"✅ Completed" on four ports** → one port is gated and enabled; two failed their gate; one
   was never gated. The old table would have had the next session trusting three units that do
   not run.
2. **KAN-100 as "sampada full Worker port"** → KAN-100 is *narad observer: PyO3*. The sampada
   full-port ticket is KAN-89.
3. **"waiting on KAN-98"** → KAN-98 never moved and sampada was worked anyway. The ordering was
   nominal.
4. **`rust_migration_progress.json`** → referenced twice; the file does not exist.
5. **KAN-97 "✅ Completed"** → it is In Progress in Jira; its child ports are Done.
   Also: the crate paths were `rust/<unit>/` when they live under `worker/rust/<unit>/`, and the
   "Files Modified/Created" table implied a committed state that does not exist.

And in the evening of the same day, the second correction:

6. **"`otp.ts` and `session.ts` gate failed, not enabled"** → both were re-scaffolded and ported
   properly with the tool's own loop, passed their gates (19/19, 247/247 and 713/713) and were
   **switched on**.
7. **"All of it uncommitted"** → the crates, the bridge blocks and the audit trail are on `main`
   (`3f2ae41`); a fresh clone builds them and matches every recorded case.
8. **"one unit enabled"** → three units are enabled. The fourth (`encryptString`) was never gated
   and is now deliberately **kept out of git** rather than merely untracked.
9. **"KAN-89 is Idea"** → closed as a duplicate of KAN-99, with a pointer. One live parent for the
   Rust port.
10. **"the Rust gate is the check"** → it is, and **CI does not run it**. A wrong Rust digest passes
    all 95 worker vitest tests; only `rust-anything gate` catches it. Recorded, not left to be
    discovered.
