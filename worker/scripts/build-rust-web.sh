#!/usr/bin/env bash
# Builds the wasm-bindgen "bundler" output the Cloudflare Workers runtime loads.
#
# The tool's own `rust-anything build` produces the **nodejs** target, whose
# glue reads the .wasm off the disk with `fs`. Cloudflare Workers have no
# filesystem, and a `.wasm` import there is a `WebAssembly.Module`, not an
# instance — so the Workers runtime needs the **bundler** target and the
# instantiation Cloudflare's Rust guide describes.
#
# Same Rust source, same lock file, two glue styles: one for Node (where the
# gate runs) and one for Workers (where the Worker runs).
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
crates=(otp-string-rs session-string-rs decrypt-string-rs)

if ! command -v cargo >/dev/null; then
  echo "cargo not found — install Rust (https://rustup.rs) and the wasm32-unknown-unknown target" >&2
  exit 1
fi
if ! command -v wasm-bindgen >/dev/null; then
  echo "wasm-bindgen not found — cargo install wasm-bindgen-cli --version 0.2.130 --locked" >&2
  exit 1
fi

for crate in "${crates[@]}"; do
  dir="$here/rust/$crate"
  lib="${crate//-/_}"

  # wasm-bindgen's CLI has to match the version in Cargo.lock, or the glue
  # and the wasm disagree about their ABI.
  wanted="$(awk '/^name = "wasm-bindgen"$/{getline; print $3}' "$dir/Cargo.lock" | tr -d '"')"
  installed="$(wasm-bindgen --version | awk '{print $2}')"
  if [ "$wanted" != "$installed" ]; then
    echo "$crate: wasm-bindgen $installed, but Cargo.lock wants $wanted" >&2
    echo "  cargo install wasm-bindgen-cli --version $wanted --locked" >&2
    exit 1
  fi

  echo "==> $crate"
  (cd "$dir" && CARGO_TARGET_DIR=target cargo build --release --target wasm32-unknown-unknown)
  rm -rf "$dir/web"
  wasm-bindgen --target bundler --out-dir "$dir/web" \
    "$dir/target/wasm32-unknown-unknown/release/$lib.wasm"
  # The bundler entry point (`<lib>.js`) loads the wasm the Node way, and the
  # type declarations describe a module shape Workers does not have. The
  # Workers glue is <lib>_bg.js plus <lib>_bg.wasm; the rest is not used.
  rm -f "$dir/web/$lib.js" "$dir/web/$lib.d.ts" "$dir/web/${lib}_bg.wasm.d.ts"
done

echo "The Workers wasm is built. It is not committed: wrangler builds it before every bundle."
