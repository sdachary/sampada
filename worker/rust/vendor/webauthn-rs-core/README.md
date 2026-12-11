# Vendored `webauthn-rs-core` 0.6.3 (wasm32 clock patch)

This is a local copy of the crates.io crate `webauthn-rs-core` 0.6.3 with a
two-line change. It is wired in with `[patch.crates-io]` in
`worker/rust/sampada-worker-rs/Cargo.toml`.

Upstream's own README is kept as `README.upstream.md`; `README.md` is this
note.

## Why it is here

`webauthn-rs-core` reads the clock with `std::time::SystemTime::now()` in two
places:

- `src/core.rs` — `WebauthnCore::register_credential`
- `src/interface.rs` — `Credential::verify_attestation`

`std::time::SystemTime::now()` **panics** on `wasm32-unknown-unknown`, the
target Cloudflare Workers runs, because that target has no OS clock. The
panic made `POST /api/v1/auth/register/finish` return **500 in production**,
so passkey sign-up was broken from the Rust auth cutover onwards.

`authenticate_credential` does not read the clock, so login was never affected.

## The change

Both call sites now use `crypto_glue::time::now()` instead. `crypto-glue` is
already a dependency of `webauthn-rs-core`; on wasm32 its `now()` reads the
JavaScript `Date.now()` through wasm-bindgen, and on native targets it is
exactly `SystemTime::now()`.

This is upstream's own fix, from kanidm/webauthn-rs PR #607
("WIP: WASM / WASI target fixes"). It is applied here rather than depended on
because upstream has not released it:

- upstream `master` is 0.6.3 and still has the bug;
- PR #607 is a work-in-progress branch at version **0.6.2**, and
  `webauthn-rs` 0.6.3 requires `webauthn-rs-core = "=0.6.3"`, so the branch
  cannot be used as a dependency.

## Removing it

When upstream ships the fix, drop the `[patch.crates-io]` entry for
`webauthn-rs-core` from `worker/rust/sampada-worker-rs/Cargo.toml` and delete
this directory.

## Licence

`webauthn-rs-core` is MPL-2.0; `LICENSE.md` is upstream's licence file.
MPL-2.0 requires modified files to carry a notice of the change, so
`src/core.rs` and `src/interface.rs` each carry one in their header.
