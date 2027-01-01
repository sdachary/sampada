import { useState } from 'react'
import { api } from '../lib/api'
import { FIELDS, toRows, rowErrors, toCsv } from '../lib/bulkEntry'
import { Button, Card } from './ui'

const blank = () => ({ date: '', description: '', amount: '', type: 'expense', category: '' })
const CHUNK = 40

export default function BulkEntry({ onSaved }) {
  const [rows, setRows] = useState([blank()])
  const [busy, setBusy] = useState(false)
  const [message, setMessage] = useState('')
  const [idempotencyKey, setIdempotencyKey] = useState('')
  const filled = rows.filter(r => r.date || r.description || r.amount)
  const bad = filled.filter(r => Object.keys(rowErrors(r)).length).length

  // Generate idempotency key if not present
  const generateKey = () => {
    const key = 'bulk-' + Date.now().toString(36) + Math.random().toString(36).slice(2)
    setIdempotencyKey(key)
  }

  const load = (text) => {
    const next = toRows(text)
    if (next.length) setRows([...filled, ...next])
  }
  const paste = (e) => {
    const text = e.clipboardData.getData('text')
    if (!/[\t\n]/.test(text)) return
    e.preventDefault()
    load(text)
  }
  const edit = (i, key, value) => setRows(rows.map((r, j) => (j === i ? { ...r, [key]: value } : r)))

  const save = async () => {
    // Use existing idempotency key or generate a new one
    const key = idempotencyKey || generateKey()
    setBusy(true)
    let left = filled, saved = 0
    const failed = []
    try {
      while (left.length) {
        const batch = left.slice(0, CHUNK)
        const res = await api.request('/api/v1/transactions/bulk_create', {
          method: 'POST',
          headers: { 'Idempotency-Key': key },
          body: JSON.stringify({ transactions_csv: toCsv(batch) }),
        })
        saved += res.imported
        for (const e of res.errors || []) failed.push({ ...batch[e.row - 2], serverError: e.error })
        left = left.slice(CHUNK)
      }
      setMessage(`Saved ${saved}.${failed.length ? ` ${failed.length} need fixing.` : ''}`)
      // Retain the key so a subsequent retry can reuse it
      if (!idempotencyKey) setIdempotencyKey(key)
    } catch (e) {
      setMessage(`Saved ${saved}, then stopped: ${e.message}. Check the list before retrying.`)
    }
    const remaining = [...failed, ...left]
    setRows(remaining.length ? remaining : [blank()])
    setBusy(false)
    if (saved) onSaved()
  }

  return (
    <Card className="card-shell card-core--pad-base">
      <p className="text-sm text-muted mb-2">Type below, or copy cells from Excel and paste into any box. Columns: date, description, amount, type, category.</p>
      <input type="file" accept=".csv,.tsv,.txt" aria-label="Open a CSV file"
        onChange={async e => { const f = e.target.files[0]; e.target.value = ''; if (f) load(await f.text()) }} />
      <div className="overflow-x-auto mt-2" onPaste={paste}>
        <table className="w-full text-sm min-w-[640px]">
          <tbody>
            {rows.map((row, i) => {
              const errors = row.date || row.description || row.amount ? rowErrors(row) : {}
              return (
                <tr key={i}>
                  {FIELDS.map(f => (
                    <td key={f} className="p-1 align-top">
                      {f === 'type' ? (
                        <select className="w-full bg-transparent border border-border-soft rounded p-1" aria-label={`Row ${i + 1} type`} value={row.type} onChange={e => edit(i, f, e.target.value)}>
                          <option value="expense">Expense</option><option value="income">Income</option>
                        </select>
                      ) : (
                        <input className={`w-full bg-transparent border rounded p-1 ${errors[f] ? 'border-danger' : 'border-border-soft'}`
                          aria-label={`Row ${i + 1} ${f}`} aria-invalid={!!errors[f]} placeholder={f} value={row[f]} onChange={e => edit(i, f, e.target.value)} />
                      )}
                      {errors[f] && <span className="text-2xs text-danger">{errors[f]}</span>}
                    </td>
                  ))}
                  <td className="p-1">
                    <Button size="sm" variant="ghost" aria-label={`Remove row ${i + 1}`} onClick={() => setRows(rows.length > 1 ? rows.filter((_, j) => j !== i) : [blank()])}>×</Button>
                    {row.serverError && <span className="text-2xs text-danger">{row.serverError}</span>}
                  </td>
                </tr>
              )
            })}
          </tbody>
        </table>
      </div>
      <div className="flex gap-2 items-center mt-2 flex-wrap">
        <Button size="sm" variant="ghost" onClick={() => setRows([...rows, blank()])}>Add row</Button>
        <Button size="sm" onClick={save} loading={busy} disabled={busy || !filled.length || bad > 0}>Save {filled.length} entries</Button>
        <span className="text-xs text-muted" role="status">{bad ? `Fix ${bad} highlighted row(s) first.` : message}</span>
      </div>
    </Card>
  )
}
