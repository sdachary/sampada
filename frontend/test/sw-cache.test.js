import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import vm from 'node:vm'

const source = readFileSync(new URL('../public/sw.js', import.meta.url), 'utf8')

function serviceWorkerHarness(fetchImpl) {
  const entries = new Map([
    ['http://localhost/api/v1/me', 'cached-financial-data'],
    ['http://localhost/assets/index-abc.js', 'cached-asset'],
  ])
  const cache = {
    async keys() { return [...entries.keys()].map((url) => ({ url })) },
    async delete(req) { return entries.delete(req.url ?? req) },
    async put(req, res) { entries.set(req.url ?? req, res) },
    async match(req) { return entries.get(req.url ?? req) },
  }
  const caches = {
    async open() { return cache },
    async match(req) { return entries.get(req.url ?? req) },
    async keys() { return [...entries.keys()] },
    async delete() { return true },
  }
  const listeners = {}
  const self = {
    location: { origin: 'http://localhost' },
    clients: { claim() {}, matchAll: async () => [] },
    registration: { showNotification() {} },
    addEventListener(type, fn) { listeners[type] = fn },
  }
  vm.runInNewContext(source, {
    self, caches, fetch: fetchImpl, URL, Promise, setTimeout, console,
  })
  return { listeners, entries, cache }
}

test('CLEAR_API_CACHE removes /api entries but keeps shell and assets', async () => {
  const { listeners, entries } = serviceWorkerHarness(async () => { throw new Error('offline') })
  let done
  listeners.message({ data: { type: 'CLEAR_API_CACHE' }, waitUntil: (p) => { done = p } })
  await done
  assert.equal(entries.has('http://localhost/api/v1/me'), false)
  assert.equal(entries.get('http://localhost/assets/index-abc.js'), 'cached-asset')
})

test('an in-flight /api fetch cannot refill the cache after logout', async () => {
  let release
  const pending = new Promise((resolve) => { release = resolve })
  const { listeners, entries } = serviceWorkerHarness(async () => pending)
  let respondWith
  listeners.fetch({
    request: { method: 'GET', url: 'http://localhost/api/v1/dashboard' },
    respondWith: (p) => { respondWith = p },
  })
  let done
  listeners.message({ data: { type: 'CLEAR_API_CACHE' }, waitUntil: (p) => { done = p } })
  await done
  release(new Response(JSON.stringify({ data: { balance: 42 } }), { status: 200 }))
  await respondWith
  assert.equal(entries.has('http://localhost/api/v1/dashboard'), false)
  assert.equal(entries.has('http://localhost/api/v1/me'), false)
})
