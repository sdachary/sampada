export const FIELDS = ['date', 'description', 'amount', 'type', 'category']
const ALIASES = {
  date: /date/i, description: /desc|narration|particular|detail/i,
  amount: /^amount|^amt|debit|withdraw/i, type: /^type|dr.?\/?cr/i, category: /categ/i,
}
const MONTHS = 'jan feb mar apr may jun jul aug sep oct nov dec'.split(' ')

/** Excel/Sheets paste is tab separated; files are comma separated with quotes. */
export function parseTable(text) {
  const sep = text.split('\n')[0].includes('\t') ? '\t' : ','
  const rows = [[]]
  let cell = '', quoted = false
  for (let i = 0; i < text.length; i++) {
    const c = text[i]
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') { cell += '"'; i++ }
      else if (c === '"') quoted = false
      else cell += c
    } else if (c === '"' && !cell) quoted = true
    else if (c === sep) { rows.at(-1).push(cell); cell = '' }
    else if (c === '\n') { rows.at(-1).push(cell); cell = ''; rows.push([]) }
    else if (c !== '\r') cell += c
  }
  rows.at(-1).push(cell)
  return rows.filter(r => r.some(v => v.trim()))
}

/** Day comes first (05/01/2026 is 5 January). Returns '' if not a real date. */
export function toISODate(value) {
  const s = String(value).trim()
  let y, m, d, p
  if ((p = s.match(/^(\d{4})-(\d{1,2})-(\d{1,2})$/))) [, y, m, d] = p
  else if ((p = s.match(/^(\d{1,2})[-/. ]([a-z]{3}|\d{1,2})[a-z]*[-/. ](\d{2}|\d{4})$/i))) {
    [, d, m, y] = p
    if (isNaN(m)) m = MONTHS.indexOf(m.toLowerCase()) + 1
  } else return ''
  if (String(y).length === 2) y = `20${y}`
  const date = new Date(Date.UTC(+y, m - 1, +d))
  return date.getUTCMonth() === m - 1 && date.getUTCDate() === +d ? date.toISOString().slice(0, 10) : ''
}

const toNumber = (v) => {
  const s = String(v).replace(/₹|rs\.?|inr|,|\s/gi, '').replace(/^\((.*)\)$/, '-$1')
  return s ? Number(s) : NaN
}

export function toRows(text) {
  const table = parseTable(text)
  if (!table.length) return []
  const head = table[0].map(h => h.trim())
  const found = FIELDS.map(f => head.findIndex(h => ALIASES[f].test(h)))
  const hasHeader = found[0] >= 0 && found[2] >= 0
  const index = hasHeader ? found : FIELDS.map((_, i) => i)
  return table.slice(hasHeader ? 1 : 0).map(cells => {
    const row = Object.fromEntries(FIELDS.map((f, i) => [f, (cells[index[i]] || '').trim()]))
    row.type = row.type ? (/^(income|cr|credit)$/i.test(row.type) ? 'income' : row.type.toLowerCase()) : 'expense'
    row.date = toISODate(row.date) || row.date
    return row
  })
}

export function rowErrors(row) {
  const errors = {}
  if (!toISODate(row.date)) errors.date = 'Use DD/MM/YYYY'
  if (!row.description.trim()) errors.description = 'Add a description'
  const n = toNumber(row.amount)
  if (!Number.isFinite(n) || n === 0) errors.amount = 'Enter a number other than 0'
  if (row.type && !['income', 'expense'].includes(row.type.toLowerCase())) errors.type = 'Use income or expense'
  return errors
}

// The server splits on newlines and expects a full timestamp for the date.
const quote = (v) => `"${String(v).replace(/[\r\n]+/g, ' ').replace(/"/g, '""')}"`
export const toCsv = (rows) => [FIELDS.join(','), ...rows.map(r => [
  `${toISODate(r.date)}T00:00:00Z`, r.description, Math.abs(toNumber(r.amount)), r.type, r.category,
].map(quote).join(','))].join('\n')

/** Stable per-batch idempotency key: same session + batch index on retry. */
export const makeBatchKey = (sessionKey, batchIndex) => `${sessionKey}-${batchIndex}`
export const newIdempotencyKey = () =>
  globalThis.crypto?.randomUUID?.() || `${Date.now()}-${Math.random().toString(36).slice(2)}`

/** CSV row numbers (header = row 1) for rows explicitly confirmed as duplicates. */
export const allowDuplicateRows = (batch) =>
  batch.flatMap((row, i) => (row.saveAnyway ? [i + 2] : []))
