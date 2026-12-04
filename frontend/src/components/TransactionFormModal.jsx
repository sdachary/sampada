import { useState, useEffect } from 'react'
import { api } from '../lib/api'
import { ResponsiveModal, Field, ConfirmDialog } from './ui'
import { useModalForm } from '../lib/useModalForm'

const TYPES = ['expense', 'income']
const FREQS = ['monthly', 'weekly', 'daily', 'yearly', 'quarterly']

export default function TransactionFormModal({ transaction, account, defaultType, onClose, onSave }) {
  const isEdit = !!transaction
  const [categories, setCategories] = useState([])
  const [confirming, setConfirming] = useState(false)
  const { form, set, saving, error, handleSubmit, handleDelete } = useModalForm({
    description: transaction?.description || '',
    amount: transaction?.amount || '',
    transaction_type: transaction?.transaction_type || defaultType || 'expense',
    transaction_date: transaction?.transaction_date || new Date().toISOString().slice(0, 10),
    budget_category_id: transaction?.budget_category_id || '',
    merchant: transaction?.merchant || '',
    notes: transaction?.notes || '',
    recurring: transaction?.recurring || false,
    recurring_frequency: transaction?.recurring_frequency || '',
  }, {
    basePath: '/api/v1/transactions',
    id: transaction?.id,
    toBody: (b) => ({
      ...b,
      amount: parseFloat(b.amount) || 0,
      budget_category_id: b.budget_category_id || null,
      recurring: b.recurring_frequency ? true : false,
      // The account this money moves in (or out of). Absent = no account, and
      // no account balance changes.
      account_id: account?.id || transaction?.account_id || null,
    }),
    onSave,
  })

  useEffect(() => {
    api.request('/api/v1/budget_categories').then(d => setCategories(Array.isArray(d) ? d : [])).catch(() => {})
  }, [])

  return (
    <ResponsiveModal className="max-w-480" open title={isEdit ? 'Edit Transaction' : 'Add Transaction'} onClose={onClose} >
      {error && <div className="alert-inline" >{error}</div>}

      {account && (
        <p className="text-sm text-muted" style={{ marginBottom: 12 }}>
          Account: <strong>{account.name}</strong>
        </p>
      )}

      <form className="col-g14" onSubmit={handleSubmit} >
        <Field label="Description *">
          <input required className="input" value={form.description} onChange={set('description')} placeholder="e.g. Grocery run" />
        </Field>

        <div className="grid-2" >
          <Field label="Amount (₹) *">
            <input required type="number" min="0" step="0.01" className="input" value={form.amount} onChange={set('amount')} placeholder="0" />
          </Field>
          <Field label="Type">
            <select className="input" value={form.transaction_type} onChange={set('transaction_type')}>
              {TYPES.map(t => <option key={t} value={t}>{t.charAt(0).toUpperCase() + t.slice(1)}</option>)}
            </select>
          </Field>
        </div>

        <div className="grid-2" >
          <Field label="Date *">
            <input required type="date" className="input" value={form.transaction_date} onChange={set('transaction_date')} />
          </Field>
          <Field label="Category">
            <select className="input" value={form.budget_category_id} onChange={set('budget_category_id')}>
              <option value="">None</option>
              {categories.map(c => <option key={c.id} value={c.id}>{c.name}</option>)}
            </select>
          </Field>
        </div>

        <Field label="Merchant">
          <input className="input" value={form.merchant} onChange={set('merchant')} placeholder="Optional" />
        </Field>

        <Field label="Recurring Frequency">
          <select className="input" value={form.recurring_frequency} onChange={set('recurring_frequency')}>
            <option value="">One-time</option>
            {FREQS.map(f => <option key={f} value={f}>{f.charAt(0).toUpperCase() + f.slice(1)}</option>)}
          </select>
        </Field>

        <Field label="Notes">
          <textarea className="input resize-v" rows="2" value={form.notes} onChange={set('notes')} placeholder="Optional notes..."  />
        </Field>

        <div className="flex-g10-mt8" >
          <button type="submit" disabled={saving} className="btn btn-primary flex-1-center" >
            {saving ? 'Saving…' : isEdit ? 'Update Transaction' : 'Add Transaction'}
          </button>
          {isEdit && (
            <button type="button" onClick={() => setConfirming(true)} disabled={saving} className="btn btn--outline btn--sm border-accent text-accent hover:bg-accent-bg">
              Delete
            </button>
          )}
        </div>
      </form>

      <ConfirmDialog
        open={confirming}
        title="Delete transaction?"
        message={`Delete "${transaction?.description}"? This cannot be undone.`}
        confirmLabel="Delete"
        danger
        onConfirm={handleDelete}
        onCancel={() => setConfirming(false)}
      />
    </ResponsiveModal>
  )
}
