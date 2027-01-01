# Sampada data entry: guide for opencode

One task at a time, one commit each. Stop and report after each. No production D1, no deploys without my approval.
Checks: `cd frontend && npm run lint && npm test && npm run build`, `cd worker && cargo test --lib`.

## 0. Make main compile (blocker)
✅ Fixed: reverted `nom` dependency from 8.0 to 7.1.3 in `worker/vendor/webauthn-rs-core/Cargo.toml` (the vendored code was written for nom 7). All 13 backend tests pass.
Done when: backend tests and the WASM build pass.

## 1. Apply the patch
`git checkout -b feat/bulk-entry && git am 0001-*.patch`
Done when, on local dev: paste 5 Excel rows on Transactions (one bad date), fix it in the sheet, save, and see correct dates and categories.

## 2. Make saving safe
- `transactions_bulk_create`: insert each batch atomically (D1 batch) and honor `Idempotency-Key`, so retrying can't duplicate.
- Unknown types become `income` today; reject them. Unknown categories are dropped silently; report them.
- Flag likely duplicates (date, amount, description) before saving.
Done when: tests cover each case.

## 3. Correct saved entries
- In `Transactions.jsx`, confirm single edit and delete work, then add search, date filter, multi-select, bulk delete with confirmation, and bulk category change.
- Add "Undo last import" (store a batch id).
Done when: a wrong import can be reversed without touching other rows.

## 4. Make the sheet easier
- Category dropdown from the user's categories.
- Column mapping step when headers aren't recognized; date-order choice (DD/MM or MM/DD).
- Enter moves down; keep the unsaved draft in `sessionStorage` and clear it on logout.
- Card layout under 640px. Let the old "Import CSV" button use this sheet, then delete the old preview.
Done when: usable by keyboard and on a 360px phone.

## 5. Excel files
Add `.xlsx` opening with a maintained, lazily loaded parser. Check its security advisories first. Parse in the browser; offer a template download.

## 6. Reuse for other data
Make columns and validation configurable, then use the sheet for debts, investments and budgets, one per commit.

## 7. Insights
After a save, show totals by month and category, the largest changes, and uncategorized entries, each linking to the filtered list.
