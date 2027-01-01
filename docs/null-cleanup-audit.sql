-- Read-only audit for rows holding the literal text 'NULL'.
-- Run against a local/staging D1 copy (never production from an agent):
--   npx wrangler d1 execute <db> --local --file docs/null-cleanup-audit.sql

-- Count rows per table with at least one 'NULL' text cell.
SELECT 'debts' AS tbl, COUNT(*) AS rows_with_text_null
FROM debts
WHERE category = 'NULL' OR due_date = 'NULL' OR emi_amount = 'NULL'
   OR household_id = 'NULL' OR interest_rate = 'NULL' OR started_at = 'NULL'
   OR currency_code = 'NULL' OR paid_amount = 'NULL' OR status = 'NULL'
   OR amount = 'NULL' OR name = 'NULL' OR notes = 'NULL'
UNION ALL
SELECT 'budgets', COUNT(*)
FROM budgets
WHERE end_date = 'NULL' OR household_id = 'NULL' OR start_date = 'NULL'
   OR currency_code = 'NULL' OR period = 'NULL'
   OR monthly_limit = 'NULL' OR notes = 'NULL'
UNION ALL
SELECT 'trips', COUNT(*)
FROM trips
WHERE destination = 'NULL' OR end_date = 'NULL' OR start_date = 'NULL'
   OR total_budget = 'NULL' OR currency = 'NULL' OR group_type = 'NULL' OR status = 'NULL'
   OR name = 'NULL' OR notes = 'NULL'
UNION ALL
SELECT 'debt_payoffs', COUNT(*)
FROM debt_payoffs
WHERE debt_free_date = 'NULL' OR extra_payment = 'NULL' OR months_saved = 'NULL'
   OR schedule = 'NULL' OR strategy = 'NULL'
   OR currency_code = 'NULL' OR name = 'NULL'
   OR total_interest_paid = 'NULL' OR total_interest_saved = 'NULL'
UNION ALL
SELECT 'households', COUNT(*)
FROM households
WHERE description = 'NULL' OR currency = 'NULL' OR name = 'NULL'
UNION ALL
SELECT 'api_credentials', COUNT(*)
FROM api_credentials
WHERE label = 'NULL' OR metadata = 'NULL'
   OR encrypted_value = 'NULL' OR provider = 'NULL';

-- Required columns holding 'NULL' need manual values, never a guessed default.
SELECT 'debts.name' AS col, id, name AS value FROM debts WHERE name = 'NULL'
UNION ALL SELECT 'debts.amount', id, amount FROM debts WHERE amount = 'NULL'
UNION ALL SELECT 'budgets.monthly_limit', id, monthly_limit FROM budgets WHERE monthly_limit = 'NULL'
UNION ALL SELECT 'trips.name', id, name FROM trips WHERE name = 'NULL'
UNION ALL SELECT 'households.name', id, name FROM households WHERE name = 'NULL';
