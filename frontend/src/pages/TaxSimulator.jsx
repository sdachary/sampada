// Income-tax simulator — old regime vs new regime, side by side.
//
// The rules live in lib/tax (a versioned FY pack + a pure engine); this page
// only collects inputs and renders what the engine returns. Nothing here
// computes tax.

import { useEffect, useMemo, useState } from 'react'
import { api } from '../lib/api'
import {
  AGE_BAND_LABELS,
  CURRENT_FY,
  FY_2026_27,
  compareRegimes,
  inputsToProfile,
  profileToInputs,
} from '../lib/tax/index.ts'
import {
  PageHeader, Card, Button, InputField, Select, Label, Badge, Table, Tabs, toast, fmtINR,
} from '../components/ui'
import { Reveal } from '../lib/motion-primitives'

const PACK = FY_2026_27

const blankForm = {
  ageBand: 'BELOW_60',
  grossIncome: '',
  salaried: false,
  section80C: '',
  section80DSelf: '',
  section80DParents: '',
  parentsSeniorCitizen: false,
  section80CCD1B: '',
  homeLoanInterest: '',
  homeLoanFullCap: true,
}

const toNumber = (v) => {
  const n = Number(v)
  return Number.isFinite(n) && n > 0 ? n : 0
}

const money = (v) => {
  const n = toNumber(v)
  return n > 0 ? String(n) : ''
}

function Row({ label, value, muted }) {
  return (
    <div className="flex items-baseline justify-between gap-3">
      <dt className="text-xs text-muted">{label}</dt>
      <dd className={`fin text-sm ${muted ? 'text-muted' : 'text-ink'}`}>{value}</dd>
    </div>
  )
}

function RegimeCard({ title, subtitle, result, cheaper, note }) {
  return (
    <Card className="card-shell card-core--pad-lg h-full">
      <div className="flex items-start justify-between gap-2 mb-2">
        <div>
          <p className="text-sm font-semibold text-ink">{title}</p>
          <p className="text-xs text-muted">{subtitle}</p>
        </div>
        {cheaper && <Badge variant="success">Cheaper here</Badge>}
      </div>
      <p className="fin font-display text-3xl font-bold text-ink">{fmtINR(result.totalTax)}</p>
      <p className="text-xs text-muted mb-3">
        total tax · {(result.effectiveRate * 100).toFixed(1)}% of gross income
      </p>
      <dl className="space-y-1">
        <Row label="Taxable income" value={fmtINR(result.taxableIncome)} />
        <Row label="Tax on slabs" value={fmtINR(result.taxBeforeRebate)} />
        <Row label="Rebate (s.156)" value={result.rebate > 0 ? `− ${fmtINR(result.rebate)}` : '—'} />
        <Row label="Surcharge" value={result.surcharge > 0 ? fmtINR(result.surcharge) : '—'} muted={result.surcharge === 0} />
        <Row label="Health & education cess" value={result.cess > 0 ? fmtINR(result.cess) : '—'} muted={result.cess === 0} />
      </dl>
      {note && <p className="text-xs text-muted mt-3 leading-relaxed">{note}</p>}
    </Card>
  )
}

function slabTable(result) {
  return (
    <Table
      columns={[
        { key: 'band', label: 'Slab' },
        { key: 'rate', label: 'Rate' },
        { key: 'taxable', label: 'Taxable', align: 'right' },
        { key: 'tax', label: 'Tax', align: 'right' },
      ]}
      rows={result.slabs.map((s, i) => ({
        id: `${s.from}-${i}`,
        cells: {
          band: s.to === null
            ? `Above ${fmtINR(s.from)}`
            : `${fmtINR(s.from)} – ${fmtINR(s.to)}`,
          rate: `${(s.rate * 100).toFixed(0)}%`,
          taxable: fmtINR(s.taxable),
          tax: fmtINR(s.tax),
        },
      }))}
      ariaLabel="Slab-wise tax"
    />
  )
}

export default function TaxSimulator() {
  const [form, setForm] = useState(blankForm)
  const [saving, setSaving] = useState(false)
  const [savedAt, setSavedAt] = useState(null)
  const [profileFY, setProfileFY] = useState(null)

  const set = (key) => (e) => {
    const value = e?.target?.type === 'checkbox' ? e.target.checked : e.target.value
    setForm((prev) => ({ ...prev, [key]: value }))
  }

  useEffect(() => {
    let cancelled = false
    api.request('/api/v1/tax/profile')
      .then((d) => {
        if (cancelled || !d?.profile) return
        const inputs = profileToInputs(d.profile)
        if (!inputs) return
        setProfileFY(d.profile.fy ?? null)
        setForm({
          ageBand: inputs.ageBand,
          grossIncome: money(inputs.grossIncome),
          salaried: inputs.salaried,
          section80C: money(inputs.section80C),
          section80DSelf: money(inputs.section80DSelf),
          section80DParents: money(inputs.section80DParents),
          parentsSeniorCitizen: inputs.parentsSeniorCitizen,
          section80CCD1B: money(inputs.section80CCD1B),
          homeLoanInterest: money(inputs.homeLoanInterest),
          homeLoanFullCap: inputs.homeLoanFullCap,
        })
      })
      .catch(() => {})
    return () => { cancelled = true }
  }, [])

  const inputs = useMemo(() => ({
    ageBand: form.ageBand,
    grossIncome: toNumber(form.grossIncome),
    salaried: form.salaried,
    section80C: toNumber(form.section80C),
    section80DSelf: toNumber(form.section80DSelf),
    section80DParents: toNumber(form.section80DParents),
    parentsSeniorCitizen: form.parentsSeniorCitizen,
    section80CCD1B: toNumber(form.section80CCD1B),
    homeLoanInterest: toNumber(form.homeLoanInterest),
    homeLoanFullCap: form.homeLoanFullCap,
  }), [form])

  const hasIncome = inputs.grossIncome > 0
  const comparison = useMemo(
    () => (hasIncome ? compareRegimes(inputs, PACK) : null),
    [hasIncome, inputs],
  )

  const save = async () => {
    setSaving(true)
    try {
      const profile = inputsToProfile(inputs, CURRENT_FY)
      await api.request('/api/v1/tax/profile', {
        method: 'PUT',
        body: JSON.stringify({ profile }),
      })
      setProfileFY(CURRENT_FY)
      setSavedAt(new Date())
      toast('Tax profile saved ✓')
    } catch (e) {
      toast(e?.message || 'Could not save the profile')
    } finally {
      setSaving(false)
    }
  }

  const bands = comparison?.crossover ?? []
  const bandText = bands.length === 0
    ? 'With these deductions the old regime does not come out ahead at any income up to ₹5 crore.'
    : `With these deductions the old regime comes out ahead only in ${bands.length === 1 ? 'one window' : `${bands.length} windows`}: ${
      bands.slice(0, 3).map((b) => (b.from === b.to ? fmtINR(b.from) : `${fmtINR(b.from)}–${fmtINR(b.to)}`)).join(', ')
    }${bands.length > 3 ? `, and ${bands.length - 3} more` : ''}.`
  const verdict = !comparison
    ? ''
    : comparison.difference === 0
      ? `Both regimes cost the same at ${fmtINR(inputs.grossIncome)} of income.`
      : `${comparison.winner === 'NEW' ? 'The new regime' : 'The old regime'} saves you ${fmtINR(comparison.difference)} at ${fmtINR(inputs.grossIncome)} of income. ${bandText}`

  return (
    <div className="space-y-5">
      <Reveal delay={0}>
        <PageHeader title="Tax Simulator">
          <p className="text-sm text-muted">
            Old regime and new regime, side by side. FY {PACK.fy} · AY {PACK.assessmentYear}.
          </p>
        </PageHeader>
      </Reveal>

      <Reveal delay={40}>
        <Card className="card-shell card-core--pad-lg">
          <div className="grid gap-3 grid-cols-1 sm:grid-cols-2 lg:grid-cols-3">
            <InputField
              label="Annual income (₹)"
              type="number"
              min="0"
              inputMode="numeric"
              value={form.grossIncome}
              onChange={set('grossIncome')}
              placeholder="1500000"
            />
            <div>
              <Label htmlFor="age-band">Age band</Label>
              <Select
                id="age-band"
                className="select"
                value={form.ageBand}
                onChange={set('ageBand')}
                options={Object.entries(AGE_BAND_LABELS).map(([value, label]) => ({ value, label }))}
              />
              <p className="field__hint">Moves the old-regime basic exemption limit.</p>
            </div>
            <div className="flex items-end">
              <label className="flex items-center gap-2 text-sm text-ink">
                <input type="checkbox" checked={form.salaried} onChange={set('salaried')} />
                Salaried (standard deduction applies)
              </label>
            </div>
          </div>

          <p className="text-sm font-semibold text-ink mt-5 mb-2">Deductions — old regime only</p>
          <div className="grid gap-3 grid-cols-1 sm:grid-cols-2 lg:grid-cols-3">
            <InputField
              label="80C — EPF, ELSS, PPF, insurance (₹)"
              type="number"
              min="0"
              value={form.section80C}
              onChange={set('section80C')}
              placeholder="150000"
              hint={`Capped at ${fmtINR(PACK.caps.section80C)} (s.123).`}
            />
            <InputField
              label="80CCD(1B) — extra NPS (₹)"
              type="number"
              min="0"
              value={form.section80CCD1B}
              onChange={set('section80CCD1B')}
              placeholder="50000"
              hint={`Capped at ${fmtINR(PACK.caps.section80CCD1B)} (s.124(3)).`}
            />
            <InputField
              label="80D — health insurance, you and family (₹)"
              type="number"
              min="0"
              value={form.section80DSelf}
              onChange={set('section80DSelf')}
              placeholder="25000"
              hint={`Capped at ${fmtINR(PACK.caps.healthInsuranceSelf.regular)}, or ${fmtINR(PACK.caps.healthInsuranceSelf.seniorCitizen)} if a senior citizen (s.126).`}
            />
            <InputField
              label="80D — health insurance, parents (₹)"
              type="number"
              min="0"
              value={form.section80DParents}
              onChange={set('section80DParents')}
              placeholder="50000"
              hint={`Capped at ${fmtINR(PACK.caps.healthInsuranceParents.regular)}, or ${fmtINR(PACK.caps.healthInsuranceParents.seniorCitizen)} for a senior-citizen parent (s.126).`}
            />
            <InputField
              label="Home-loan interest (₹)"
              type="number"
              min="0"
              value={form.homeLoanInterest}
              onChange={set('homeLoanInterest')}
              placeholder="200000"
              hint={`Self-occupied property, capped at ${fmtINR(PACK.caps.homeLoanInterest.selfOccupied)} (s.22).`}
            />
            <div className="space-y-2">
              <label className="flex items-center gap-2 text-sm text-ink">
                <input type="checkbox" checked={form.parentsSeniorCitizen} onChange={set('parentsSeniorCitizen')} />
                Parents are senior citizens
              </label>
              <label className="flex items-center gap-2 text-sm text-ink">
                <input type="checkbox" checked={form.homeLoanFullCap} onChange={set('homeLoanFullCap')} />
                Home bought or built with borrowed capital within five years
              </label>
            </div>
          </div>

          <div className="flex gap-2 flex-wrap items-center mt-4">
            <Button onClick={save} disabled={saving} loading={saving}>
              {saving ? 'Saving…' : 'Save profile'}
            </Button>
            {savedAt && (
              <span className="text-xs text-muted">Saved {savedAt.toLocaleTimeString('en-IN')}</span>
            )}
            {profileFY && profileFY !== CURRENT_FY && (
              <Badge variant="warning">Saved profile is from FY {profileFY}</Badge>
            )}
          </div>
        </Card>
      </Reveal>

      {!hasIncome ? (
        <Reveal delay={80}>
          <Card className="card-shell card-core--pad-lg">
            <p className="text-sm font-semibold text-ink">Enter your annual income</p>
            <p className="text-sm text-muted mt-1">
              The comparison appears once the income box has a number in it. Nothing is assumed
              about your salary, deductions or family — every field starts empty.
            </p>
          </Card>
        </Reveal>
      ) : (
        <>
          <Reveal delay={80}>
            <Card className="card-shell card-shell--elevated card-core--pad-lg border-t-3 border-t-accent">
              <p className="text-sm font-semibold text-ink mb-1">What it comes to</p>
              <p className="text-sm text-ink leading-relaxed">{verdict}</p>
            </Card>
          </Reveal>

          <Reveal delay={120}>
            <div className="grid gap-4 grid-cols-1 lg:grid-cols-2">
              <RegimeCard
                title="New regime"
                subtitle={`s.202 — the default · standard deduction ${fmtINR(PACK.newRegime.standardDeduction)}`}
                result={comparison.newRegime}
                cheaper={comparison.winner === 'NEW'}
                note="80C, 80D, 80CCD(1B) and home-loan interest do not count under the new regime (s.202(2))."
              />
              <RegimeCard
                title="Old regime"
                subtitle={`Opt for it under s.202(4) · standard deduction ${fmtINR(PACK.oldRegime.standardDeduction)}`}
                result={comparison.oldRegime}
                cheaper={comparison.winner === 'OLD'}
                note="Your Chapter VI deductions count here, and so does home-loan interest on a self-occupied property."
              />
            </div>
          </Reveal>

          <Reveal delay={160}>
            <Card className="card-shell card-core--pad-lg">
              <p className="text-sm font-semibold text-ink mb-2">How the tax is built</p>
              <Tabs
                tabs={[
                  { key: 'new', label: 'New regime', content: slabTable(comparison.newRegime) },
                  { key: 'old', label: 'Old regime', content: slabTable(comparison.oldRegime) },
                ]}
              />
              <div className="mt-4">
                <p className="text-sm font-semibold text-ink mb-2">Deductions — old regime</p>
                <Table
                  columns={[
                    { key: 'item', label: 'Item' },
                    { key: 'claimed', label: 'Claimed', align: 'right' },
                    { key: 'allowed', label: 'Allowed', align: 'right' },
                  ]}
                  rows={comparison.oldRegime.deductions.map((d) => ({
                    id: d.section + d.label,
                    cells: {
                      item: `${d.label} · ${d.section}${d.note ? ` — ${d.note}` : ''}`,
                      claimed: d.claimed > 0 ? fmtINR(d.claimed) : '—',
                      allowed: d.allowed > 0 ? fmtINR(d.allowed) : '—',
                    },
                  }))}
                  ariaLabel="Deductions applied under the old regime"
                />
                <p className="text-xs text-muted mt-2">
                  The new regime allows only the standard deduction from this list.
                </p>
              </div>
            </Card>
          </Reveal>
        </>
      )}

      <Reveal delay={200}>
        <Card className="card-shell card-core--pad-base">
          <p className="text-xs font-semibold text-ink">Informational only — not tax advice.</p>
          <p className="text-xs text-muted mt-1 leading-relaxed">
            Rules verified {PACK.verifiedOn} against the {PACK.act} and the Finance Bill 2026:
            {' '}
            {PACK.sources.map((s, i) => (
              <span key={s.url}>
                {i > 0 && ', '}
                <a href={s.url} target="_blank" rel="noreferrer" className="underline">{s.label}</a>
              </span>
            ))}
            . Special-rate income (capital gains, dividends), clubbing, foreign tax and advance-tax
            interest are not modelled; a CA will see more than this page does.
          </p>
        </Card>
      </Reveal>
    </div>
  )
}
