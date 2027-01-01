import test from 'node:test'
import assert from 'node:assert/strict'
import { toRows, toCsv, rowErrors } from '../src/lib/bulkEntry.js'

// Test 1: Unknown category is preserved in the row (the server handles it)
test('unknown category is parsed', () => {
  const [row] = toRows('2026-01-05,Rent,12500,expense,UnknownCategory')
  assert.strictEqual(row.category, 'UnknownCategory')
})

// Test 2: rowErrors validates date, description, amount
test('rowErrors validates date, description, amount', () => {
  const [row] = toRows('31/02/2026,Tea,0')
  assert.deepEqual(Object.keys(rowErrors(row)), ['date', 'amount'])
})

// Test 3: Valid row has no errors
test('valid row has no errors', () => {
  const [row] = toRows('2026-01-05,Rent,12500')
  assert.deepEqual(rowErrors(row), {})
})

// Test 4: Excel paste with headers, Indian dates and amounts
test('Excel paste with headers, Indian dates and amounts', () => {
  const [row] = toRows('Date\tNarration\tAmount\n05/01/2026\tRent\t₹12,500')
  assert.deepEqual(rowErrors(row), {})
  assert.match(toCsv([row]), /"2026-01-05T00:00:00Z","Rent","12500","expense"/)
})
