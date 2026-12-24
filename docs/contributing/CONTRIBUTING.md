# Contributing to Sampada

## Philosophy

Sampada follows one rule: **debt first, then wealth.** Every contribution should serve this philosophy. Features that undermine the debt-first priority won't be merged regardless of technical quality.

## How to Contribute

1. Fork the repo
2. Create a feature branch (`git checkout -b feat/my-feature`)
3. Make your changes
4. Run the verification gates:
   ```bash
   cd worker && cargo test --lib && cargo build --release --lib --target wasm32-unknown-unknown
   cd ../frontend && npm run lint && npm test && npm run build && npm run size
   ```
5. Open a PR to `main` (CI runs Rust gates, wasm dry-run, frontend tests/lint/size/Lighthouse, and the public-tree boundary + gitleaks checks)

## Secrets

Production identifiers and secrets live in SOPS-encrypted env files (never in git)
and Cloudflare Worker secrets. Worker local dev reads `worker/.dev.vars` (gitignored;
copy `worker/.dev.vars.example`), and `scripts/render-production-config.py` renders
the ignored `wrangler.production.toml` from an encrypted environment. Do not add
secrets, production hostnames, credential files, or database dumps to the tree —
`SAMPADA_FORBIDDEN_VALUES` guards the public tree in CI.

## What We Accept

- Bug fixes and security patches (always welcome)
- New financial data providers (Yahoo Finance, Twelve Data, Alpha Vantage adapters)
- Debt payoff strategy improvements
- AI model provider integrations
- International market support
- UI/UX improvements that stay true to the philosophy
- Test coverage improvements

## What We Don't Accept

- Features that encourage taking on debt for investing
- Gamification that prioritizes investing over debt payoff
- Ads, affiliate links, or sponsored features
- Telemetry or data collection without explicit user consent
- AI features that require paid subscriptions

## Code Standards

- Native Rust Cloudflare Worker in `worker/` (4-space indent, `cargo fmt` / `cargo clippy`)
- React 19 SPA in `frontend/` (Vite, hand-rolled CSS with design tokens, oxlint)
- `cargo test --lib` for Worker logic; `node:test` + Playwright + Lighthouse CI for the frontend
- No external bank sync — all data is user-entered or imported locally in the browser

## First Time?

Look for issues tagged `good-first-issue` or ask in the discussions.
