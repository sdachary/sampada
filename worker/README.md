# Sampada Worker

Native Rust Cloudflare Worker (`sampada-worker-rs`), the sole API for `/api/v1/*`
plus the cron jobs. D1 `sampada-db`, R2 `sampada-storage`, and Workers AI are
bound directly; the SPA calls it same-origin, so there is no Pages proxy and no
TypeScript worker.

## Layout

- `migrations/` — forward-only D1 SQL migrations (`0001`–`0013`)
- `rust/sampada-worker-rs/` — the Worker crate (159 routes, `#[event(scheduled)]`)
- `rust/{otp,session,decrypt,encrypt}-string-rs/` — Rust leaf ports gated by
  `rust-anything` against recorded cases
- `rust/vendor/` — patched `webauthn-rs-core` (wasm clock fix)

## Dev

```bash
cd rust/sampada-worker-rs
cargo test
cargo build --release --lib --target wasm32-unknown-unknown
wasm-bindgen --target bundler --out-dir build \
  target/wasm32-unknown-unknown/release/sampada_worker_rs.wasm
npx wrangler dev            # :8788; frontend/vite.config.js proxies /api/v1 here
```

## Deploy

Render ignored production config from the encrypted environment file with
`sops exec env ... python3 scripts/render-production-config.py`, then:

```bash
cd rust/sampada-worker-rs
cargo build --release --lib --target wasm32-unknown-unknown
wasm-bindgen --target bundler --out-dir build \
  target/wasm32-unknown-unknown/release/sampada_worker_rs.wasm
npx wrangler deploy --config wrangler.production.toml
```

Migrations: `npx wrangler d1 migrations apply sampada-db --remote` (use the
Wrangler OAuth profile; the SOPS Cloudflare token lacks D1 scope).
