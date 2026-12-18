-- 0013: vectors for task 316 semantic transaction search.
-- One row per transaction, scoped by user_id so brute-force queries never
-- cross tenants. The BLOB is 384 Float32 values (bge-small / finance-v1).
CREATE TABLE IF NOT EXISTS transaction_embeddings (
  transaction_id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL,
  model TEXT NOT NULL,
  embedding BLOB NOT NULL,
  created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_transaction_embeddings_user ON transaction_embeddings(user_id);
