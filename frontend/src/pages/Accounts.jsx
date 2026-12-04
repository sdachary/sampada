import { useState } from 'react'
import { useResource } from '../lib/useResource'
import { Card, Button, Skeleton, EmptyState, PageHeader } from '../components/ui'
import { Reveal } from '../lib/motion-primitives'
import AccountFormModal from '../components/AccountFormModal'
import AccountTransferModal from '../components/AccountTransferModal'
import TransactionFormModal from '../components/TransactionFormModal'

const TYPE_LABEL = { bank: 'Bank', cash: 'Cash', wallet: 'Wallet' }

function money(account, value) {
  const symbol = account.currency_symbol || '₹'
  return `${symbol}${(Number(value) || 0).toLocaleString('en-IN')}`
}

function AccountCard({ account, onMoneyIn, onMoneyOut, onMove, onEdit, onRemove }) {
  const balance = Number(account.balance) || 0
  return (
    <Card className="card-shell card-shell--interactive card-core--pad-base">
      <div className="flex justify-between items-start mb-2">
        <div className="flex-1 min-w-0">
          <p className="text-base font-medium text-ink truncate">{account.name}</p>
          <p className="text-sm text-muted">
            {TYPE_LABEL[account.account_type] || account.account_type} · {account.currency_code}
          </p>
        </div>
        <p className={`fin font-display text-lg font-semibold whitespace-nowrap ml-3 ${balance < 0 ? 'text-accent' : 'text-ink'}`}>
          {money(account, balance)}
        </p>
      </div>

      <div className="flex gap-2 mt-2">
        <Button variant="ghost" size="sm" onClick={onMoneyIn}>Money in</Button>
        <Button variant="ghost" size="sm" onClick={onMoneyOut}>Money out</Button>
        <Button variant="ghost" size="sm" onClick={onMove}>Move</Button>
      </div>

      <div className="flex gap-2 mt-2 pt-2 border-t border-border-soft">
        <Button variant="ghost" size="sm" onClick={onEdit}>Edit</Button>
        <Button variant="ghost" size="sm" onClick={onRemove} className="text-muted">Remove</Button>
      </div>
    </Card>
  )
}

export default function Accounts() {
  const { items: accounts, loading, modal, setModal, closeModal, saved, remove, fetch } = useResource('/api/v1/accounts')
  const [moveFrom, setMoveFrom] = useState(null)
  const [moneyFor, setMoneyFor] = useState(null)

  // Totals per currency — summing balances across currencies would be a lie.
  const totals = {}
  for (const a of accounts) {
    const code = a.currency_code || 'INR'
    totals[code] = (totals[code] || 0) + (Number(a.balance) || 0)
  }

  if (loading) return (
    <div className="space-y-3">
      <Skeleton className="skeleton-title w-32" />
      <Skeleton className="skeleton-text w-48" />
      {[1,2,3].map(i => <Skeleton key={i} className="skeleton-card" />)}
    </div>
  )

  return (
    <div className="space-y-5">
      <Reveal delay={0}>
        <PageHeader
          title="Accounts"
          action={<Button onClick={() => setModal('new')}>+ Add</Button>}
        />
      </Reveal>

      {Object.keys(totals).length > 0 && (
        <Reveal delay={50}>
          <div className="flex gap-4 flex-wrap">
            {Object.entries(totals).map(([code, total]) => (
              <p key={code} className="fin text-sm text-muted">
                {code} {total.toLocaleString('en-IN')}
              </p>
            ))}
          </div>
        </Reveal>
      )}

      <Reveal delay={100}>
        {accounts.length === 0 ? (
          <EmptyState
            illustration="generic"
            title="No accounts yet"
            action="+ Add Account"
            onAction={() => setModal('new')}
          >
            Add the cash you hold — a bank account, cash in hand, a wallet — and track
            what moves between them.
          </EmptyState>
        ) : (
          <div className="space-y-2">
            {accounts.map(a => (
              <AccountCard
                key={a.id}
                account={a}
                onMoneyIn={() => setMoneyFor({ account: a, type: 'income' })}
                onMoneyOut={() => setMoneyFor({ account: a, type: 'expense' })}
                onMove={() => setMoveFrom(a)}
                onEdit={() => setModal(a)}
                onRemove={() => remove(a)}
              />
            ))}
          </div>
        )}
      </Reveal>

      {accounts.length > 0 && (
        <p className="text-11-faint">
          Removing an account keeps its transactions — it stops counting towards your balances.
        </p>
      )}

      {modal && (
        <AccountFormModal
          account={modal === 'new' ? null : modal}
          onClose={closeModal}
          onSave={saved}
        />
      )}

      {moveFrom && (
        <AccountTransferModal
          source={moveFrom}
          accounts={accounts}
          onClose={() => setMoveFrom(null)}
          onSave={() => { setMoveFrom(null); fetch() }}
        />
      )}

      {moneyFor && (
        <TransactionFormModal
          transaction={null}
          account={moneyFor.account}
          defaultType={moneyFor.type}
          onClose={() => setMoneyFor(null)}
          onSave={() => { setMoneyFor(null); fetch() }}
        />
      )}
    </div>
  )
}
