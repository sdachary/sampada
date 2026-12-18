// D1 vector store for task 316. One BLOB (384 Float32s) per transaction, always
// read with `WHERE user_id = ?` — tenant isolation is in the query, not the UI.
//
// ponytail: brute-force cosine. Fine while a household has <= ~2k transactions
// (one D1 read + 2k dot products is a few ms). Beyond that, add a [[vectorize]]
// binding, upsert on write and query with `topK` — keep this module's interface.

const DIMENSION = 384;
const BYTES = DIMENSION * 4;

export type StoredVector = { id: string; vector: number[] };

export function encodeVector(vector: number[]): Uint8Array {
  return new Uint8Array(new Float32Array(vector).buffer);
}

export function decodeVector(raw: ArrayBuffer | Uint8Array | null | undefined): number[] | null {
  if (!raw) return null;
  const bytes = raw instanceof Uint8Array ? raw : new Uint8Array(raw);
  if (bytes.byteLength !== BYTES) return null;
  return Array.from(new Float32Array(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + BYTES)));
}

export async function storeVectors(
  db: D1Database, userId: string, entries: StoredVector[],
): Promise<number> {
  const now = new Date().toISOString();
  for (const entry of entries) {
    await db.prepare(
      `INSERT INTO transaction_embeddings (transaction_id, user_id, model, embedding, created_at)
       VALUES (?, ?, ?, ?, ?)
       ON CONFLICT(transaction_id) DO UPDATE SET
         embedding = excluded.embedding, model = excluded.model, user_id = excluded.user_id`,
    ).bind(entry.id, userId, 'finance-embeddings-v1', encodeVector(entry.vector), now).run();
  }
  return entries.length;
}

export async function loadVectors(db: D1Database, userId: string): Promise<StoredVector[]> {
  const rows = await db.prepare(
    'SELECT transaction_id, embedding FROM transaction_embeddings WHERE user_id = ?',
  ).bind(userId).all<{ transaction_id: string; embedding: ArrayBuffer | Uint8Array | null }>();
  const out: StoredVector[] = [];
  for (const row of rows.results) {
    const vector = decodeVector(row.embedding);
    if (vector) out.push({ id: row.transaction_id, vector });
  }
  return out;
}

export async function deleteVector(db: D1Database, transactionId: string): Promise<void> {
  await db.prepare('DELETE FROM transaction_embeddings WHERE transaction_id = ?')
    .bind(transactionId).run();
}

export function cosine(a: number[], b: number[]): number {
  let dot = 0; let na = 0; let nb = 0;
  for (let i = 0; i < DIMENSION; i++) {
    dot += a[i] * b[i]; na += a[i] * a[i]; nb += b[i] * b[i];
  }
  return na && nb ? dot / Math.sqrt(na * nb) : 0;
}

export function rank(query: number[], stored: StoredVector[], limit: number) {
  return stored
    .map((row) => ({ id: row.id, score: Math.round(cosine(query, row.vector) * 10000) / 10000 }))
    .filter((r) => r.score > 0)
    .sort((a, b) => b.score - a.score)
    .slice(0, limit);
}
