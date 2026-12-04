import { useState, useEffect, useRef } from 'react'
import { api } from '../lib/api'
import { expressionValue } from '../lib/calc.ts'

const TYPES = ['expense', 'income']

const INCOME_WORDS = ['earned', 'salary', 'received', 'credit', 'income', 'freelance', 'refund', 'cashback', 'dividend', 'interest']

// The keypad. Digits and operators append to the expression; "Use" writes the
// live total into the amount field. "0" spans two columns and "Use" spans two
// rows so the grid closes up on a phone.
const CALC_KEYS = [
  { label: 'C', aria: 'Clear', kind: 'fn' },
  { label: '⌫', aria: 'Backspace', kind: 'fn' },
  { label: '÷', aria: 'Divide', kind: 'op' },
  { label: '×', aria: 'Multiply', kind: 'op' },
  { label: '7' }, { label: '8' }, { label: '9' },
  { label: '−', aria: 'Subtract', kind: 'op' },
  { label: '4' }, { label: '5' }, { label: '6' },
  { label: '+', aria: 'Add', kind: 'op' },
  { label: '1' }, { label: '2' }, { label: '3' },
  { label: '0', span: true },
  { label: '.', aria: 'Decimal point' },
]

const CALC_OPERATORS = '+-−×÷'

function parseNaturalInput(text) {
  if (!text.trim()) return null
  const lower = text.toLowerCase()

  // Detect type from keywords
  const type = INCOME_WORDS.some(w => lower.includes(w)) ? 'income' : 'expense'

  // Extract amount: ₹1234, 1234, ₹1,234.56, 1234.56
  const amountMatch = text.match(/₹?\s*([\d,]+(?:\.\d{1,2})?)/)
  const amount = amountMatch ? parseFloat(amountMatch[1].replace(/,/g, '')) : null

  // Description: everything that isn't the amount or ₹ symbol
  let desc = text.replace(/₹/g, '').replace(/[\d,]+(?:\.\d{1,2})?/, '').trim()
  // Clean up leading/trailing punctuation
  desc = desc.replace(/^[\s\-–—:·,]+|[\s\-–—:·,]+$/g, '').trim()

  return { amount, description: desc, type }
}

// Lightweight bottom-sheet quick-log. Intentionally slimmer than
// TransactionFormModal — NL input first, form fields as fallback.
export default function QuickLogSheet({ open, onClose, onSaved, online }) {
  const [categories, setCategories] = useState([])
  const [rules, setRules] = useState([])
  const [nlInput, setNlInput] = useState('')
  const [description, setDescription] = useState('')
  const [amount, setAmount] = useState('')
  const [transactionType, setTransactionType] = useState('expense')
  const [categoryId, setCategoryId] = useState('')
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState(null)
  const [calcOpen, setCalcOpen] = useState(false)
  const [expr, setExpr] = useState('')
  const inputRef = useRef(null)
  const [isMobile, setIsMobile] = useState(false)

  const calcValue = expressionValue(expr)

  useEffect(() => {
    if (!open) return
    const checkMobile = () => setIsMobile(window.innerWidth < 640)
    checkMobile()
    window.addEventListener('resize', checkMobile)
    return () => window.removeEventListener('resize', checkMobile)
  }, [open])

  useEffect(() => {
    if (open) {
      setError(null)
      setNlInput('')
      api.request('/api/v1/budget_categories').then(d => setCategories(Array.isArray(d) ? d : [])).catch(() => {})
      api.request('/api/v1/categorization_rules').then(d => setRules(Array.isArray(d) ? d : [])).catch(() => {})
      setTimeout(() => inputRef.current?.focus(), 100)
    }
  }, [open])

  const reset = () => {
    setNlInput('')
    setDescription('')
    setAmount('')
    setTransactionType('expense')
    setCategoryId('')
    setExpr('')
  }

  // Keypad: append a digit or an operator. An operator typed after another
  // operator replaces it (so "499++120" never happens), and a second decimal
  // point in the same number is ignored.
  const pressCalcKey = (key) => {
    if (key.label === 'C') { setExpr(''); return }
    if (key.label === '⌫') { setExpr(prev => prev.slice(0, -1)); return }
    setExpr(prev => {
      const last = prev.slice(-1)
      if (CALC_OPERATORS.includes(key.label)) {
        if (CALC_OPERATORS.includes(last)) return prev.slice(0, -1) + key.label
        if (!prev) return prev
        return prev + key.label
      }
      if (key.label === '.') {
        const segment = prev.split(/[+\-−×÷]/).pop()
        if (segment.includes('.')) return prev
      }
      return prev + key.label
    })
  }

  // Put the live total into the amount field and get out of the way.
  const useCalcTotal = () => {
    if (calcValue === null) return
    setAmount(String(calcValue))
    setExpr('')
    setCalcOpen(false)
  }

  // Parse NL input and update form fields
  const handleNlChange = (val) => {
    setNlInput(val)
    const parsed = parseNaturalInput(val)
    if (parsed) {
      if (parsed.amount !== null && !isNaN(parsed.amount)) setAmount(String(parsed.amount))
      if (parsed.description) setDescription(parsed.description)
      setTransactionType(parsed.type)
      const hit = rules.find(r => parsed.description?.toLowerCase().includes(r.match_text))
      if (hit) setCategoryId(hit.category_id)
    }
  }

  // On Enter in NL input, submit directly if we have amount+description
  const handleNlKeyDown = (e) => {
    if (e.key === 'Enter' && amount && description) {
      e.preventDefault()
      handleSubmit(e)
    }
  }

  const handleSubmit = async (e) => {
    e.preventDefault()
    if (!online || saving || !amount || !description) return
    setSaving(true)
    setError(null)
    try {
      await api.request('/api/v1/transactions', {
        method: 'POST',
        body: JSON.stringify({
          description,
          amount: Number(amount),
          transaction_type: transactionType,
          transaction_date: new Date().toISOString().slice(0, 10),
          budget_category_id: categoryId || null,
          recurring: false,
        }),
      })
      reset()
      onSaved()
    } catch (err) {
      setError(err.message)
    } finally {
      setSaving(false)
    }
  }

  if (!open) return null

  const overlayStyle = isMobile
    ? { position: 'fixed', inset: 0, background: 'rgba(21,20,15,0.4)', zIndex: 'var(--z-overlay)' }
    : { position: 'fixed', inset: 0, background: 'rgba(21,20,15,0.4)', zIndex: 'var(--z-overlay)', display: 'flex', alignItems: 'center', justifyContent: 'center', padding: 16 }

  const formStyle = isMobile
    ? {
        position: 'fixed', left: 0, right: 0, bottom: 0, zIndex: 'var(--z-modal)',
        background: 'var(--paper-card)', borderTop: '1px solid var(--line)',
        borderRadius: '16px 16px 0 0', padding: '20px 20px calc(20px + env(safe-area-inset-bottom))',
        boxShadow: '0 -8px 30px rgba(21,20,15,0.2)', maxWidth: 480, margin: '0 auto',
        maxHeight: '90vh', overflowY: 'auto',
      }
    : {
        position: 'fixed', zIndex: 'var(--z-modal)',
        background: 'var(--paper-card)', border: '1px solid var(--line)',
        borderRadius: 16, padding: '24px 24px 28px',
        boxShadow: '0 8px 30px rgba(21,20,15,0.2)', maxWidth: 480,
        maxHeight: '90vh', overflowY: 'auto',
        top: '50%', left: '50%', transform: 'translate(-50%, -50%)',
      }

  return (
    <>
      <div onClick={onClose} style={overlayStyle} />
      <form onSubmit={handleSubmit} style={formStyle}>
        <div className="spread-mb16" >
          <p style={{ fontSize: 15, fontWeight: 600, letterSpacing: '-0.01em' }}>Quick log</p>
          <button type="button" onClick={onClose} aria-label="Close"
            style={{ background: 'none', border: 'none', color: 'var(--ink-faint)', cursor: 'pointer', padding: 4 }}>
            ✕
          </button>
        </div>

        {error && (
          <div style={{ background: 'var(--coral-bg)', color: 'var(--coral)', padding: '10px 14px', borderRadius: 8, fontSize: 13, marginBottom: 14 }}>{error}</div>
        )}

        {calcOpen ? (
          /* Calculator mode: the keypad takes the window's place, so the
             sheet stays as tall as a phone screen and never needs scrolling. */
          <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div id="quick-log-calc" role="group" aria-label="Amount calculator"
              style={{ border: '1px solid var(--line)', borderRadius: 12, padding: 10, background: 'var(--paper-dark)' }}>
              <div style={{ display: 'flex', alignItems: 'baseline', justifyContent: 'space-between', gap: 10, marginBottom: 8 }}>
                <span style={{ fontSize: 14, color: 'var(--ink-soft)', fontVariantNumeric: 'tabular-nums', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                  {expr || '—'}
                </span>
                <span aria-live="polite" style={{ fontSize: 19, fontWeight: 700, whiteSpace: 'nowrap', color: calcValue === null ? 'var(--ink-faint)' : 'var(--ink)' }}>
                  {calcValue === null ? '—' : `₹${calcValue.toLocaleString('en-IN', { maximumFractionDigits: 2 })}`}
                </span>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(4, 1fr)', gap: 6 }}>
                {CALC_KEYS.map((key, i) => (
                  <button
                    key={`${key.label}-${i}`}
                    type="button"
                    aria-label={key.aria || key.label}
                    onClick={() => pressCalcKey(key)}
                    style={{
                      gridColumn: key.span ? '1 / span 2' : undefined,
                      minHeight: 42, borderRadius: 10, border: '1px solid var(--line)',
                      background: 'var(--paper-card)', color: 'var(--ink)',
                      fontSize: 17, fontWeight: 500, cursor: 'pointer',
                    }}>
                    {key.label}
                  </button>
                ))}
                <button
                  type="button"
                  aria-label="Use the total as the amount"
                  onClick={useCalcTotal}
                  disabled={calcValue === null}
                  style={{
                    gridColumn: 4, gridRow: '4 / span 2', borderRadius: 10, border: 'none',
                    background: calcValue === null ? 'var(--paper-card)' : 'var(--coral)',
                    color: calcValue === null ? 'var(--ink-faint)' : '#fff',
                    fontSize: 15, fontWeight: 600,
                    cursor: calcValue === null ? 'not-allowed' : 'pointer',
                  }}>
                  Use
                </button>
              </div>
            </div>
            <button type="button" onClick={() => { setCalcOpen(false); setExpr('') }}
              style={{ background: 'none', border: 'none', color: 'var(--ink-soft)', fontSize: 13, cursor: 'pointer', padding: 2 }}>
              Cancel
            </button>
          </div>
        ) : (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          {/* NL input — type naturally, e.g. "₹500 lunch" or "earned 50000 salary" */}
          <div>
            <input
              ref={inputRef}
              className="input"
              value={nlInput}
              onChange={(e) => handleNlChange(e.target.value)}
              onKeyDown={handleNlKeyDown}
              placeholder="₹500 lunch, earned 50000 salary…"
              style={{ fontSize: 17, fontWeight: 500 }}
            />
            <p className="text-11-faint mt-4" >
              Type naturally — amount and description are detected
            </p>
          </div>

          {/* Editable fields — pre-filled from NL input */}
          <div style={{ display: 'grid', gridTemplateColumns: '1.35fr 1.65fr', gap: 8 }}>
            <div>
              <div className="spread-mb4" style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}>
                <p className="label-caps-sm" style={{ whiteSpace: 'nowrap' }}>Amount (₹)</p>
                <button
                  type="button"
                  onClick={() => setCalcOpen(true)}
                  aria-expanded={false}
                  aria-controls="quick-log-calc"
                  style={{
                    fontSize: 11, fontWeight: 500, padding: '3px 9px', borderRadius: 999, whiteSpace: 'nowrap',
                    border: '1px solid var(--line)', background: 'transparent', color: 'var(--ink-soft)', cursor: 'pointer',
                  }}>
                  Calc
                </button>
              </div>
              <input type="number" min="0" step="0.01" className="input" value={amount} onChange={(e) => setAmount(e.target.value)}
                placeholder="0" required style={{ fontSize: 18, fontWeight: 600 }} />
            </div>
            <div>
              <p className="label-caps-sm mb-4" >Description</p>
              <input className="input" value={description} onChange={(e) => setDescription(e.target.value)} placeholder="e.g. Grocery run" required />
            </div>
          </div>

          <div className="flex-g8" >
            <div className="flex-1" >
              <p className="label-caps-sm mb-4" >Type</p>
              <div className="flex-g6" >
                {TYPES.map(t => (
                  <button key={t} type="button" onClick={() => setTransactionType(t)}
                    style={{
                      flex: 1, padding: '6px 10px', borderRadius: 999, border: '1px solid var(--line)',
                      background: transactionType === t ? 'var(--coral)' : 'transparent',
                      color: transactionType === t ? '#fff' : 'var(--ink-soft)', fontSize: 12, cursor: 'pointer', fontWeight: 500,
                    }}>
                    {t.charAt(0).toUpperCase() + t.slice(1)}
                  </button>
                ))}
              </div>
            </div>
            <div className="flex-1" >
              <p className="label-caps-sm mb-4" >Category</p>
              <select className="input" value={categoryId} onChange={(e) => setCategoryId(e.target.value)} style={{ fontSize: 12 }}>
                <option value="">None</option>
                {categories.map(c => <option key={c.id} value={c.id}>{c.name}</option>)}
              </select>
            </div>
          </div>

          <button type="submit" disabled={saving || !online} className="btn btn-primary"
            style={{ justifyContent: 'center', marginTop: 4, opacity: !online ? 0.5 : undefined, cursor: !online ? 'not-allowed' : undefined }}>
            {saving ? 'Saving…' : online ? 'Log transaction' : 'Offline — edits disabled'}
          </button>
          {!online && (
            <p style={{ fontSize: 11, color: 'var(--ink-faint)', textAlign: 'center' }}>You're offline. Reconnect to log this transaction.</p>
          )}
        </div>
        )}
      </form>
    </>
  )
}
