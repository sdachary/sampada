import test from 'node:test'
import assert from 'node:assert/strict'
import { toRows, toCsv, rowErrors, makeBatchKey, newIdempotencyKey, allowDuplicateRows } from '../src/lib/bulkEntry.js'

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

test('unknown type is preserved and flagged, not silently coerced to income or expense', () => {
  const [row] = toRows('2026-01-05,Rent,12500,transfer,Rent')
  assert.equal(row.type, 'transfer')
  assert.equal(rowErrors(row).type, 'Use income or expense')
  assert.match(toCsv([row]), /"2026-01-05T00:00:00Z","Rent","12500","transfer"/)
})

test('idempotency key is stable per batch on retry and distinct per batch', () => {
  const session = newIdempotencyKey()
  assert.ok(session && typeof session === 'string')
  assert.equal(makeBatchKey(session, 0), makeBatchKey(session, 0))
  assert.notEqual(makeBatchKey(session, 0), makeBatchKey(session, 1))
})

test('only rows marked Save anyway are sent as allow_duplicates', () => {
  const batch = [
    { date: '2026-01-05', description: 'Tea', amount: '20', type: 'expense', category: '' },
    { date: '2026-01-05', description: 'Tea', amount: '20', type: 'expense', category: '', saveAnyway: true },
  ]
  assert.deepEqual(allowDuplicateRows(batch), [3])
  assert.deepEqual(allowDuplicateRows(batch.slice(0, 1)), [])
})
