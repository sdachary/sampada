// Rebalance v2 — order basket export (spec §6).
// BUY rows only: Symbol, Qty, Estimated Cost. A broker-readable CSV.

export interface OrderBasketRow {
  instrument: string;
  suggestedQty: number;
  actualCost: number;
}

export function buildOrderBasketCsv(rows: OrderBasketRow[]): string {
  const lines = ['Symbol,Qty,Estimated Cost'];
  for (const r of rows) {
    if (!r.suggestedQty || r.suggestedQty <= 0) continue;
    lines.push(`${r.instrument},${r.suggestedQty},${Number(r.actualCost || 0).toFixed(2)}`);
  }
  return lines.join('\n');
}
