#!/usr/bin/env bash
# Clear the local development state.
#
# Most of the work happens in the cloud (Cloudflare Workers, Pages, GitHub
# Actions), so the laptop does not need to carry local dev data or build
# caches around. Everything this script removes is regenerated on demand:
# the local D1 from the migrations, the wasm bundle from cargo + wasm-bindgen,
# the SPA from vite build.
#
#   ./scripts/clean-local.sh          # local state + caches
#   ./scripts/clean-local.sh --all    # also drop node_modules (npm ci to restore)
#
set -euo pipefail
cd "$(dirname "$0")/.."

removed() { printf '  removed %s\n' "$1"; }

echo "Clearing local development state..."

# Wrangler local state: the local D1 (users, sessions, fixtures), KV, caches.
for dir in .wrangler worker/.wrangler worker/rust/sampada-worker-rs/.wrangler frontend/.wrangler; do
  if [ -d "$dir" ]; then
    rm -rf "$dir"
    removed "$dir"
  fi
done

# Cargo build caches. The committed wasm bundle in
# worker/rust/sampada-worker-rs/build is what deploys; target/ is only a cache.
for dir in worker/rust/*/target; do
  if [ -d "$dir" ]; then
    rm -rf "$dir"
    removed "$dir"
  fi
done

# Frontend build output and test reports.
for dir in frontend/dist frontend/playwright-report frontend/test-results; do
  if [ -d "$dir" ]; then
    rm -rf "$dir"
    removed "$dir"
  fi
done

if [ "${1:-}" = "--all" ]; then
  echo "Removing node_modules (npm ci to restore)..."
  for dir in frontend/node_modules worker/node_modules; do
    if [ -d "$dir" ]; then
      rm -rf "$dir"
      removed "$dir"
    fi
  done
fi

echo "Done. Nothing tracked by git was touched."
