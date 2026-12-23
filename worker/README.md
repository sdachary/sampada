# Sampada Worker

Native Rust Cloudflare Worker (crate `sampada-worker-rs`), the sole API for
`/api/v1/*` plus the cron jobs. D1 `sampada-db-example`, R2 `sampada-storage`,
and Workers AI are bound directly; the SPA calls it same-origin, so there is no
Pages proxy and no TypeScript worker.

## Layout

- `Cargo.toml`, `Cargo.lock`, `src/` — the Worker crate (159 routes, `#[event(scheduled)]`)
- `build/` — `shim.mjs` + wasm-bindgen "bundler" output
- `wrangler.toml` — dev config; `wrangler.production.toml` is generated and ignored
- `migrations/` — forward-only D1 SQL migrations (`0001`–`0013`)
- `rust/{otp,session,decrypt,encrypt}-string-rs/` — Rust leaf ports gated by
  `rust-anything` against recorded cases
- `rust/vendor/` — patched `webauthn-rs-core` (wasm clock fix)

## Dev

```bash
cargo test --lib
cargo build --release --lib --target wasm32-unknown-unknown
wasm-bindgen --target bundler --out-dir build \
  target/wasm32-unknown-unknown/release/sampada_worker_rs.wasm
npx wrangler dev            # :8788; frontend/vite.config.js proxies /api/v1 here
```

## Deploy

Render ignored production config from the encrypted environment file with
`sops exec env ... python3 scripts/render-production-config.py`, then:

```bash
cargo build --release --lib --target wasm32-unknown-unknown
wasm-bindgen --target bundler --out-dir build \
  target/wasm32-unknown-unknown/release/sampada_worker_rs.wasm
npx wrangler deploy --config wrangler.production.toml
```

Migrations: `npx wrangler d1 migrations apply sampada-db-example --remote`
(use the Wrangler OAuth profile; the SOPS Cloudflare token lacks D1 scope).
