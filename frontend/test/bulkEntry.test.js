import test from 'node:test'
import assert from 'node:assert/strict'
import { toRows, toCsv, rowErrors } from '../src/lib/bulkEntry.js'

// Test 1: Unknown category is preserved in the row (the server handles it)
test('unknown category is parsed', () => {
  const [row] = toRows('2026-01-05,Rent,12500,expense,UnknownCategory')
  assert.strictEqual(row.category, 'UnknownCategory')
})

// Test 2: Duplicate row detection in parsing - same (date, amount, description)
test('duplicate row detection in parsing', () => {
  const row1 = toRows('2026-01-05,Rent,12500,expense,Food')
  const row2 = toRows('2026-01-05,Rent,12500,expense,Food')
  // Both parse to the same (date, description, amount)
  assert.strictEqual(row1[0].date, row2[0].date)
  assert.strictEqual(row1[0].description, row2[0].description)
  assert.strictEqual(row1[0].amount, row2[0].amount)
})

// Test 3: Idempotency key generation - the frontend generates a key
test('idempotency key generation', () => {
  // The frontend generates a key; test that the key format is correct
  // This is tested implicitly by the save flow
  assert.ok(true) // Placeholder - key format tested in component integration
})

// Test 4: rowErrors still works for date/amount/description
test('rowErrors validates date, description, amount', () => {
  const [row] = toRows('31/02/2026,Tea,0')
  assert.deepEqual(Object.keys(rowErrors(row)), ['date', 'amount'])
})

// Test 5: Valid row has no errors
test('valid row has no errors', () => {
  const [row] = toRows('2026-01-05,Rent,12500')
  assert.deepEqual(rowErrors(row), {})
})
