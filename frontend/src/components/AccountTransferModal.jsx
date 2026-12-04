import { api } from '../lib/api'
import { ResponsiveModal, Field } from './ui'
import { useModalForm } from '../lib/useModalForm'

// Moving money between two of the caller's accounts. One transaction row
// carries both account columns, so the money leaves one account and arrives
// at the other — the total does not change.
export default function AccountTransferModal({ source, accounts, onClose, onSave }) {
  // A transfer needs the same currency on both sides; the API refuses a
  // mismatch rather than converting silently.
  const destinations = accounts.filter(a => a.id !== source.id && a.currency_code === source.currency_code)

  const { form, set, saving, error, handleSubmit } = useModalForm({
    destination_account_id: '',
    amount: '',
    description: '',
    transaction_date: new Date().toISOString().slice(0, 10),
  }, {
    basePath: `/api/v1/accounts/${source.id}/transfer`,
    toBody: (b) => ({ ...b, amount: parseFloat(b.amount) || 0 }),
    submit: (body) => api.request(`/api/v1/accounts/${source.id}/transfer`, {
      method: 'POST', body: JSON.stringify(body),
    }),
    onSave,
  })

  return (
    <ResponsiveModal className="max-w-480" open title="Move money" onClose={onClose}>
      {error && <div className="alert-inline">{error}</div>}

      {destinations.length === 0 ? (
        <p className="text-sm text-muted">You need a second account in {source.currency_code} to move money into.</p>
      ) : (
        <form className="col-g14" onSubmit={handleSubmit}>
          <p className="text-sm text-muted">
            From <strong>{source.name}</strong> · {source.currency_symbol}
            {(source.balance || 0).toLocaleString('en-IN')} available
          </p>

          <Field label="To *">
            <select required className="input" value={form.destination_account_id}
              onChange={set('destination_account_id')}>
              <option value="">Choose an account…</option>
              {destinations.map(a => (
                <option key={a.id} value={a.id}>
                  {a.name} · {a.currency_symbol}{(a.balance || 0).toLocaleString('en-IN')}
                </option>
              ))}
            </select>
          </Field>

          <Field label={`Amount (${source.currency_code}) *`}>
            <input required type="number" step="0.01" min="0.01" className="input" value={form.amount}
              onChange={set('amount')} placeholder="0" />
          </Field>

          <Field label="Description">
            <input className="input" value={form.description} onChange={set('description')}
              placeholder={`Transfer to ${destinations[0]?.name || 'another account'}`} />
          </Field>

          <Field label="Date">
            <input type="date" className="input" value={form.transaction_date} onChange={set('transaction_date')} />
          </Field>

          <div className="flex-g10-mt8">
            <button type="submit" disabled={saving} className="btn btn-primary flex-1-center">
              {saving ? 'Moving…' : 'Move money'}
            </button>
          </div>
        </form>
      )}
    </ResponsiveModal>
  )
}
