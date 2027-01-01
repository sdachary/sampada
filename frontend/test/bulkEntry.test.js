import test from 'node:test'
import assert from 'node:assert/strict'
import { toRows, toCsv, rowErrors } from '../src/lib/bulkEntry.js'

test('Excel paste with headers, Indian dates and amounts', () => {
  const [row] = toRows('Date\tNarration\tAmount\n05/01/2026\tRent\t₹12,500')
  assert.deepEqual(rowErrors(row), {})
  assert.match(toCsv([row]), /"2026-01-05T00:00:00Z","Rent","12500","expense"/)
})

test('impossible dates and zero amounts are flagged', () => {
  const [row] = toRows('31/02/2026,Tea,0')
  assert.deepEqual(Object.keys(rowErrors(row)), ['date', 'amount'])
})
