// The real browser WebAuthn ceremony test of the whole auth stack.
// Self-contained: local D1 migrations + both workers + vite dev.
// Chromium-only (virtual authenticator via CDP).
//
// Two workers, like production: the Rust worker owns /api/v1/auth (port 8788)
// and the TypeScript worker owns the app routes (port 8787). They share one
// local D1 through --persist-to, so the session the Rust worker issues is the
// session the TypeScript worker reads.
import { test, expect } from '@playwright/test'
import { execSync, spawn } from 'node:child_process'

const WORKER_PORT = 8787
const AUTH_WORKER_PORT = 8788
const VITE_PORT = 5173

let workerProc, authWorkerProc, viteProc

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
  // The TypeScript worker's build step compiles the Rust leaf crates, so a
  // cold cargo cache makes the first start slow.
  test.setTimeout(300000)

  // Idempotent local D1 migrations (proven A4 pattern). The Rust worker is
  // pointed at the same state directory, so one migration run covers both.
  execSync('npm run db:migrate:local', { cwd: '../worker', stdio: 'pipe' })

  workerProc = spawn('npx', ['wrangler', 'dev', '--port', String(WORKER_PORT)], { cwd: '../worker', detached: true, stdio: 'pipe' })
  // The dev overrides matter: the browser only accepts an RP ID that is a
  // registrable suffix of the page's origin, so the dev origin
  // http://localhost:5173 needs RP_ID=localhost, not the production
  // vayalabs.in.
  authWorkerProc = spawn('npx', ['wrangler', 'dev', '--persist-to', '../../.wrangler/state', '--var', 'ENVIRONMENT:development', '--var', 'RP_ID:localhost', '--var', 'ALLOWED_ORIGINS:http://localhost:5173'], {
    cwd: '../worker/rust/sampada-worker-rs',
    detached: true,
    stdio: 'pipe',
  })
  viteProc = spawn('npx', ['vite', '--port', String(VITE_PORT), '--strictPort'], {
    cwd: '.',
    detached: true,
    stdio: 'pipe',
  })

  const workerUp = await waitFor(`http://localhost:${WORKER_PORT}/up`)
  const authWorkerUp = await waitFor(`http://localhost:${AUTH_WORKER_PORT}/up`)
  const viteUp = await waitFor(`http://localhost:${VITE_PORT}`)
  if (!workerUp || !authWorkerUp || !viteUp) {
    console.warn('A5.2: local infra did not come up; skipping passkey ceremony suite')
    test.skip()
  }
})

test.afterAll(async () => {
  for (const proc of [workerProc, authWorkerProc, viteProc]) {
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
