// The real browser WebAuthn ceremony test of the whole auth stack.
// Self-contained: local D1 migrations + the Rust worker + vite dev.
// Chromium-only (virtual authenticator via CDP).
//
// One Rust worker owns the entire /api/v1 surface (port 8788), matching
// production; the Vite dev server proxies /api/v1 to it.
import { test, expect } from '@playwright/test'
import { execSync, spawn } from 'node:child_process'

const WORKER_PORT = 8788
const VITE_PORT = 5173

let workerProc, viteProc

async function waitFor(url, timeoutMs = 120000) {
  const start = Date.now()
  while (Date.now() - start < timeoutMs) {
    try {
      const res = await fetch(url)
      if (res.ok) return true
    } catch {}
    await new Promise((r) => setTimeout(r, 500))
  }
  return false
}

test.beforeAll(async () => {
  // A cold wasm/cargo cache makes the first worker start slow.
  test.setTimeout(300000)

  // Idempotent local D1 migrations; wrangler dev uses the same
  // worker/.wrangler/state directory for its local D1.
  execSync('npx wrangler d1 migrations apply sampada-db-example --local', {
    cwd: '../worker',
    stdio: 'pipe',
  })

  // RP_ID=localhost is a registrable suffix of the dev origin
  // http://localhost:5173 (wrangler.toml already sets the dev vars).
  workerProc = spawn('npx', ['wrangler', 'dev', '--port', String(WORKER_PORT)], {
    cwd: '../worker',
    detached: true,
    stdio: 'pipe',
  })
  viteProc = spawn('npx', ['vite', '--port', String(VITE_PORT), '--strictPort'], {
    cwd: '.',
    detached: true,
    stdio: 'pipe',
  })

  const workerUp = await waitFor(`http://localhost:${WORKER_PORT}/up`)
  const viteUp = await waitFor(`http://localhost:${VITE_PORT}`)
  if (!workerUp || !viteUp) {
    console.warn('A5.2: local infra did not come up; skipping passkey ceremony suite')
    test.skip()
  }
})

test.afterAll(async () => {
  for (const proc of [workerProc, viteProc]) {
    if (proc) {
      try { process.kill(-proc.pid, 'SIGTERM') } catch {}
    }
  }
})

test.use({ baseURL: `http://localhost:${VITE_PORT}` })

test('register → dashboard, session survives reload, login with resident key', async ({ context, page }) => {
  test.setTimeout(120000) // three WebAuthn ceremonies + server spawns — 30s default is tight
  // Virtual authenticator via CDP
  const cdp = await context.newCDPSession(page)
  await cdp.send('WebAuthn.enable')
  await cdp.send('WebAuthn.addVirtualAuthenticator', {
    options: { protocol: 'ctap2', transport: 'internal', hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true },
  })

  // Every /me must answer 200. Asserting on the response, not on the URL:
  // after a reload the URL is still /dashboard for a moment, so a
  // waitForURL alone passes even when the session is dead and the SPA is
  // about to bounce the user to /login.
  const meStatuses = []
  page.on('response', (res) => {
    if (res.url().includes('/api/v1/auth/me')) meStatuses.push(res.status())
  })

  // Test 1: register via passkey
  const email = `a5.2+${Date.now()}@example.com`
  await page.goto('/register')
  await page.fill('input[placeholder="First name"] >> nth=0', 'Test')
  await page.fill('input[placeholder="Last name"] >> nth=0', 'User')
  await page.fill('input[placeholder="Email"] >> nth=0', email)
  await page.check('input[type="checkbox"]')
  await page.click('text=Create account with passkey')
  await page.waitForURL('**/dashboard**', { timeout: 15000 })
  expect(page.url()).toContain('/dashboard')

  // Test 2: session survives reload (worker /me via checkAuth fallback)
  const meAfterReload = page.waitForResponse((r) => r.url().includes('/api/v1/auth/me'))
  await page.reload()
  const me = await meAfterReload
  expect(me.status(), 'the session cookie must still authenticate /me').toBe(200)
  await page.waitForTimeout(500) // let a failed session bounce the SPA to /login
  expect(page.url()).toContain('/dashboard')

  // Test 3: login after cookie clear — same context on purpose: resident keys
  // live in this context's virtual authenticator; a fresh context has none.
  await context.clearCookies()
  await page.goto('/login')
  await page.fill('input[placeholder="Email"]', email)
  await page.click('text=Use passkey')
  await page.waitForURL('**/dashboard**', { timeout: 15000 })
  expect(page.url()).toContain('/dashboard')

  // No /me anywhere in the flow may have failed.
  expect(meStatuses.filter((s) => s !== 200)).toEqual([])
})
