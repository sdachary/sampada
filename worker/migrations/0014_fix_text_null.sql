-- Repair the literal text 'NULL' written by earlier update handlers.
-- Idempotent: every UPDATE is guarded by `= 'NULL'`, so a second run is a no-op.
-- `name` and `notes` are deliberately untouched (a user may have typed "NULL").
-- Required columns (name, amount, monthly_limit) are listed for manual review
-- in docs/null-cleanup-audit.sql; their values are never guessed here.

UPDATE debts SET
  category = NULL,
  due_date = NULL,
  emi_amount = NULL,
  household_id = NULL,
  interest_rate = NULL,
  started_at = NULL,
  currency_code = 'INR',
  paid_amount = '0.0',
  status = 'active'
WHERE category = 'NULL' OR due_date = 'NULL' OR emi_amount = 'NULL'
   OR household_id = 'NULL' OR interest_rate = 'NULL' OR started_at = 'NULL'
   OR currency_code = 'NULL' OR paid_amount = 'NULL' OR status = 'NULL';

UPDATE budgets SET
  end_date = NULL,
  household_id = NULL,
  start_date = NULL,
  currency_code = 'INR',
  period = 'monthly'
WHERE end_date = 'NULL' OR household_id = 'NULL' OR start_date = 'NULL'
   OR currency_code = 'NULL' OR period = 'NULL';

UPDATE trips SET
  destination = NULL,
  end_date = NULL,
  start_date = NULL,
  total_budget = NULL,
  currency = 'INR',
  group_type = 'friends',
  status = 'active'
WHERE destination = 'NULL' OR end_date = 'NULL' OR start_date = 'NULL'
   OR total_budget = 'NULL' OR currency = 'NULL'
   OR group_type = 'NULL' OR status = 'NULL';

UPDATE debt_payoffs SET
  debt_free_date = NULL,
  extra_payment = NULL,
  months_saved = NULL,
  schedule = NULL,
  strategy = NULL,
  currency_code = 'INR',
  total_interest_paid = NULL,
  total_interest_saved = NULL
WHERE debt_free_date = 'NULL' OR extra_payment = 'NULL' OR months_saved = 'NULL'
   OR schedule = 'NULL' OR strategy = 'NULL' OR currency_code = 'NULL'
   OR total_interest_paid = 'NULL' OR total_interest_saved = 'NULL';

UPDATE households SET
  description = NULL,
  currency = 'INR'
WHERE description = 'NULL' OR currency = 'NULL';

UPDATE api_credentials SET
  label = NULL,
  metadata = NULL
WHERE label = 'NULL' OR metadata = 'NULL';
