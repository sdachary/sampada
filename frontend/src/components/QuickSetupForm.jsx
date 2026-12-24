// Guided first-run setup: enter salary, monthly expenses and loans/EMIs directly
// (no PDF/CSV needed) and see a debt-first insight immediately.
import { useState } from 'react'
import { api } from '../lib/api'
import { echoAmount } from '../lib/amounts'
import { Button, Card, Field, toast } from './ui'

const emptyLoan = () => ({ name: '', amount: '', emi_amount: '', interest_rate: '' })
const positive = (v) => {
  const n = Number(v)
  return Number.isFinite(n) && n > 0 ? n : 0
}

export default function QuickSetupForm({ currencySymbol = '₹', onSaved }) {
  const [salary, setSalary] = useState('')
  const [expenses, setExpenses] = useState('')
  const [loans, setLoans] = useState([emptyLoan()])
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')

  const monthlyIncome = positive(salary)
  const monthlyExpenses = positive(expenses)
  const monthlyEmi = loans.reduce((sum, l) => sum + positive(l.emi_amount), 0)
  const outstanding = loans.reduce((sum, l) => sum + positive(l.amount), 0)
  const left = monthlyIncome - monthlyExpenses - monthlyEmi
  const emiPct = monthlyIncome ? Math.round((monthlyEmi / monthlyIncome) * 100) : 0
  const months = monthlyEmi > 0 ? Math.ceil(outstanding / monthlyEmi) : 0

  const updateLoan = (i, key, value) =>
    setLoans((prev) => prev.map((loan, j) => (j === i ? { ...loan, [key]: value } : loan)))

  const save = async () => {
    const namedLoans = loans.filter((l) => l.name.trim())
    if (monthlyIncome <= 0 && namedLoans.length === 0) {
      setError('Enter your monthly salary or at least one loan to see insights.')
      return
    }
    setError('')
    setBusy(true)
    const today = new Date().toISOString().slice(0, 10)
    try {
      if (monthlyIncome > 0) {
        await api.request('/api/v1/transactions', {
          method: 'POST',
          body: JSON.stringify({
            description: 'Monthly salary',
            amount: monthlyIncome,
            transaction_type: 'income',
            transaction_date: today,
            recurring: true,
            recurring_frequency: 'monthly',
          }),
        })
      }
      if (monthlyExpenses > 0) {
        await api.request('/api/v1/transactions', {
          method: 'POST',
          body: JSON.stringify({
            description: 'Monthly expenses',
            amount: monthlyExpenses,
            transaction_type: 'expense',
            transaction_date: today,
            recurring: true,
            recurring_frequency: 'monthly',
          }),
        })
      }
      for (const loan of namedLoans) {
        await api.request('/api/v1/debts', {
          method: 'POST',
          body: JSON.stringify({
            name: loan.name.trim(),
            amount: positive(loan.amount),
            emi_amount: positive(loan.emi_amount) || null,
            interest_rate: positive(loan.interest_rate) || null,
            status: 'active',
          }),
        })
      }
      toast('Setup saved — your insights are ready ✓')
      onSaved?.()
    } catch (err) {
      setError(err.message || 'Could not save; please try again')
    } finally {
      setBusy(false)
    }
  }

  return (
    <Card className="card-shell card-core--pad-lg space-y-4">
      <div>
        <p className="text-base font-semibold text-ink">Start with your numbers</p>
        <p className="text-sm text-muted mt-1">
          Type your monthly salary and loans below — no PDF or spreadsheet needed.
          We turn them into a clear debt-first plan on your dashboard.
        </p>
      </div>

      <div className="grid gap-3 sm:grid-cols-2">
        <Field label={`Monthly salary (${currencySymbol})`}>
          <input type="number" min="0" step="0.01" inputMode="decimal" className="input"
            placeholder="e.g. 75000" value={salary} onChange={(e) => setSalary(e.target.value)} />
        </Field>
        <Field label={`Monthly expenses (${currencySymbol}, optional)`}>
          <input type="number" min="0" step="0.01" inputMode="decimal" className="input"
            placeholder="e.g. 30000" value={expenses} onChange={(e) => setExpenses(e.target.value)} />
        </Field>
      </div>

      <div className="space-y-2">
        <div className="flex items-center justify-between">
          <p className="text-sm font-semibold text-ink">Loans &amp; EMIs</p>
          <Button variant="ghost" size="sm" onClick={() => setLoans((prev) => [...prev, emptyLoan()])}>
            + Add loan
          </Button>
        </div>
        {loans.map((loan, i) => (
          <div key={i} className="space-y-2">
            <div className="grid gap-2 grid-cols-2 sm:grid-cols-4 items-end">
              <Field label="Loan name">
                <input className="input" placeholder="e.g. Home loan" value={loan.name}
                  onChange={(e) => updateLoan(i, 'name', e.target.value)} />
              </Field>
              <Field label={`Outstanding (${currencySymbol})`}>
                <input type="number" min="0" step="0.01" inputMode="decimal" className="input"
                  placeholder="0" value={loan.amount}
                  onChange={(e) => updateLoan(i, 'amount', e.target.value)} />
              </Field>
              <Field label={`EMI / month (${currencySymbol})`}>
                <input type="number" min="0" step="0.01" inputMode="decimal" className="input"
                  placeholder="0" value={loan.emi_amount}
                  onChange={(e) => updateLoan(i, 'emi_amount', e.target.value)} />
              </Field>
              <Field label="Interest % (optional)">
                <input type="number" min="0" step="0.1" inputMode="decimal" className="input"
                  placeholder="0" value={loan.interest_rate}
                  onChange={(e) => updateLoan(i, 'interest_rate', e.target.value)} />
              </Field>
            </div>
            {loans.length > 1 && (
              <Button variant="ghost" size="sm" onClick={() => setLoans((prev) => prev.filter((_, j) => j !== i))}>
                Remove loan
              </Button>
            )}
          </div>
        ))}
      </div>

      {(monthlyIncome > 0 || monthlyEmi > 0) && (
        <div className="rounded-xl border border-border bg-surface p-4 space-y-1">
          <p className="text-sm font-semibold text-ink">Your instant insight</p>
          <p className="text-sm text-muted leading-relaxed">
            EMIs take <strong className="text-ink">{monthlyIncome ? `${emiPct}%` : '—'}</strong> of your salary
            {monthlyIncome > 0 && <> · <strong className="text-ink">{echoAmount(Math.max(0, left), currencySymbol)}</strong> left after expenses &amp; EMIs</>}
            {months > 0 && <> · debt-free in about <strong className="text-ink">{months} month{months === 1 ? '' : 's'}</strong> at current EMIs</>}
          </p>
          <p className="text-xs text-muted">
            {emiPct > 40
              ? 'EMIs over 40% of salary — focus on the smallest high-interest loan first.'
              : 'Balanced start — clear the highest-interest debt first, then build investments.'}
          </p>
        </div>
      )}

      {error && <p className="text-sm text-danger" role="alert">{error}</p>}
      <Button variant="primary" loading={busy} onClick={save}>Save &amp; see my dashboard</Button>
    </Card>
  )
}
