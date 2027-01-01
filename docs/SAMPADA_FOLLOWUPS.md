# Sampada follow-ups (spec for opencode)

## How to work through this
- Do **one task at a time, in order**. Stop after each and report before starting the next.
- Before editing, reproduce or confirm the problem in the code. If it isn't real, say so and skip it.
- One commit per task. Tick the box here in the same commit.
- Don't refactor unrelated code. Don't touch `worker/vendor/`.
- Never run against production D1. Use local or staging, and ask me before any remote migration or deploy.

**Checks after every task**
```
cd frontend && npm run lint && npm test && npm run build
cd worker && cargo test --lib
cd worker && cargo build --release --lib --target wasm32-unknown-unknown
```
CI pins Rust 1.100.1 (`.github/workflows/ci.yml`).

---

## [x] 0. Apply and verify the first patch
- If the branch lacks it: `git am 0001-*.patch` on `fix/null-writes-and-offline-safety`.
- Run all checks, including the WASM build (not run when the patch was made).
- On local D1 (`wrangler dev`, port 8788): create a debt with a due date, clear it, and confirm `SELECT typeof(due_date)` returns `null`.
- Send `"amount": "abc"` in a debt update and confirm a 400.

**Done when:** checks pass and both manual tests behave as described.

## [x] 1. Clear cached API data on logout (privacy)
- `frontend/public/sw.js` caches `/api` responses for offline reading, and `logout` in `src/lib/auth.jsx` doesn't remove them.
- Remove cached `/api/` entries on logout and on an expired session (401 from `/me`). Keep the app shell and hashed assets.
- Make sure a request still in flight can't refill the cache after logout.

**Done when:** log in, browse, log out, go offline: no financial data is readable from Cache Storage.

## [x] 2. Clean up rows holding the text 'NULL'
- First write read-only `SELECT` counts for `debts`, `budgets`, `trips`, `debt_payoffs`, `households`, `api_credentials`, and show me the results.
- Then add `worker/migrations/0014_fix_text_null.sql`.
  - Nullable columns: set to real `NULL`.
  - Columns with defaults (`status`, `paid_amount`, `currency`): restore the default from `0001_initial.sql`.
  - Required columns (`name`, `amount`, `monthly_limit`): list the rows for manual review. Don't guess values.
- `name` and `notes` could contain a user-typed "NULL", so ask before changing those.

**Done when:** the migration is safe to run twice on local D1.

## [x] 3. Make offline replay idempotent
- The queue sends `Idempotency-Key`. `migrations/0006_idempotency_keys.sql` creates a table, but no code in `worker/src` uses it.
- The table has `key_hash`, `status` (pending/done), `response_json` and `expires_at`. It has no user column, so include the user id in the hash (`user:method:path:key`).
- For mutating requests with the header: reserve the key before running the handler, store the response, and return it on a repeat.
- Handle two simultaneous requests with one key (the second gets 409, which the queue keeps).
- Don't store failed 5xx results as final.

**Done when:** sending the same create twice makes one row, with tests.

## [ ] 4. Keep people signed in through network failures
- In `src/lib/auth.jsx`, any `/me` error sets the user to `null` and redirects to login.
- Only 401 should do that. `workerRequest` in `src/lib/api.js` must attach `err.status`.
- For network errors and 5xx, show a retry or read-only offline state. The server stays the authority on access.

**Done when:** reloading `/dashboard` offline doesn't bounce to login, and an expired session still does.

## [ ] 5. Protect unsynced changes
- Logout now discards the queue silently. If it isn't empty, ask for confirmation with the pending count (both logout buttons: `Layout.jsx`, `Settings.jsx`).
- Store the user id on each queued entry and replay only the signed-in user's entries. This covers expired sessions on shared devices.

**Done when:** user B can never send user A's queued writes, with a test.

## [ ] 6. Validate inputs on create and update
- Audit the money and date fields: negative or non-finite amounts, empty required names, invalid dates, unknown currency codes.
- Return 400 or 422 using the existing `AppError` variants. Check that required fields can't be set to null.
- Show the server's message next to the form.

**Done when:** each rule has a test. Propose the rules to me before coding.

## [ ] 7. Lint warnings
- `npm run lint` reported 57 warnings. Fix real bugs first (hooks, unused results), in small commits.
- Don't silence rules to get to zero.

## [ ] 8. Browser tests and final pass
```
npm run preview -- --port 4173
npx playwright test test/mount.test.js test/accessibility.test.js test/visual-smoke.test.js
```
- Fix failures caused by tasks 0–7. Report older ones separately.
- Write the PR description: what changed, how it was tested, what's left.
