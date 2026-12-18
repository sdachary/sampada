import { defineConfig, loadEnv } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'

export default defineConfig(({ mode }) => {
  const env = loadEnv(mode, process.cwd(), '')
  const siteUrl = new URL(env.VITE_PUBLIC_SITE_URL || 'http://localhost:5173')
  if (siteUrl.protocol !== 'https:' && siteUrl.hostname !== 'localhost') {
    throw new Error('VITE_PUBLIC_SITE_URL must use HTTPS (except localhost)')
  }
  const publicSiteUrl = siteUrl.origin

  return {
    plugins: [
      react(),
      tailwindcss(),
      {
        name: 'sampada-public-site-url',
        transformIndexHtml(html) {
          return html.replaceAll('__PUBLIC_SITE_URL__', publicSiteUrl)
        },
        // public/ files are copied verbatim; substitute there too so sitemap
        // and robots never carry a tracked production host.
        closeBundle() {
          for (const name of ['robots.txt', 'sitemap.xml']) {
            const file = resolve('dist', name)
            if (existsSync(file)) {
              writeFileSync(file, readFileSync(file, 'utf8').replaceAll('__PUBLIC_SITE_URL__', publicSiteUrl))
            }
          }
        },
      },
    ],
    server: {
      proxy: {
        '/api/worker': { target: 'http://localhost:8787', changeOrigin: true, rewrite: (p) => p.replace(/^\/api\/worker/, '') },
        // The Rust auth worker owns /api/v1/auth/*. Production routes that
        // path to it on the configured domain; local development proxies it
        // to the Rust worker on :8788.
        '/api/v1/auth': { target: 'http://localhost:8788', changeOrigin: true },
      },
    },
  }
})
