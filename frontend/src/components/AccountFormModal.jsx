import { ResponsiveModal, Field } from './ui'
import { useModalForm } from '../lib/useModalForm'

// A credit card is not an account — it is a liability, and sampada models
// liabilities as debts.
const TYPES = [
  { value: 'bank', label: 'Bank' },
  { value: 'cash', label: 'Cash' },
  { value: 'wallet', label: 'Wallet' },
]

export default function AccountFormModal({ account, onClose, onSave }) {
  const isEdit = !!account
  const { form, set, saving, error, handleSubmit, handleDelete } = useModalForm({
    name: account?.name || '',
    account_type: account?.account_type || 'bank',
    currency_code: account?.currency_code || 'INR',
    opening_balance: account?.opening_balance ?? '',
  }, {
    basePath: '/api/v1/accounts',
    id: account?.id,
    toBody: (b) => ({
      name: b.name,
      account_type: b.account_type,
      currency_code: b.currency_code,
      opening_balance: b.opening_balance === '' ? 0 : (parseFloat(b.opening_balance) || 0),
    }),
    onSave,
  })

  return (
    <ResponsiveModal className="max-w-480" open title={isEdit ? 'Edit Account' : 'Add Account'} onClose={onClose}>
      {error && <div className="alert-inline">{error}</div>}

      <form className="col-g14" onSubmit={handleSubmit}>
        <Field label="Name *">
          <input required className="input" value={form.name} onChange={set('name')} placeholder="e.g. HDFC Savings" />
        </Field>

        <div className="grid-2">
          <Field label="Type">
            <select className="input" value={form.account_type} onChange={set('account_type')}>
              {TYPES.map(t => <option key={t.value} value={t.value}>{t.label}</option>)}
            </select>
          </Field>
          <Field label="Currency">
            <input className="input" value={form.currency_code} onChange={set('currency_code')} placeholder="INR" />
          </Field>
        </div>

        <div>
          <Field label="Opening balance">
            <input type="number" step="0.01" min="0" className="input" value={form.opening_balance}
              onChange={set('opening_balance')} placeholder="0" />
          </Field>
          <p className="text-11-faint mt-4">What is in the account right now. Money in and out after this adds to it.</p>
        </div>

        <div className="flex-g10-mt8">
          <button type="submit" disabled={saving} className="btn btn-primary flex-1-center">
            {saving ? 'Saving…' : isEdit ? 'Update Account' : 'Add Account'}
          </button>
          {isEdit && (
            <button type="button" onClick={handleDelete} disabled={saving}
              className="btn btn--outline btn--sm border-accent text-accent hover:bg-accent-bg">
              Remove
            </button>
          )}
        </div>
      </form>
    </ResponsiveModal>
  )
}
