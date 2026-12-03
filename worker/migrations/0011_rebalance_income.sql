-- 0011: rebalance income engine + bucket funding method.
-- monthly_fixed_expenses: the monthly expense target the dividend sleeve should cover.
-- allocation_method: FIXED_SPLIT (today's behaviour) | TARGET_DRIFT (fund the underweight bucket first).
ALTER TABLE rebalance_configs ADD COLUMN monthly_fixed_expenses NUMERIC(12,2) DEFAULT 0;
ALTER TABLE rebalance_configs ADD COLUMN allocation_method TEXT DEFAULT 'FIXED_SPLIT';
