import { defineConfig, loadEnv } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'
import { transform } from 'esbuild'
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { brotliCompressSync, constants } from 'node:zlib'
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
        // and robots never carry a tracked production host, and re-minify the
        // prebuilt pdf.js worker (saves ~67 KB raw on every deploy).
        async closeBundle() {
          for (const name of ['robots.txt', 'sitemap.xml']) {
            const file = resolve('dist', name)
            if (existsSync(file)) {
              writeFileSync(file, readFileSync(file, 'utf8').replaceAll('__PUBLIC_SITE_URL__', publicSiteUrl))
            }
          }
          const assets = resolve('dist', 'assets')
          if (!existsSync(assets)) return
          for (const name of readdirSync(assets)) {
            if (!/^pdf\.worker\.min-.*\.mjs$/.test(name)) continue
            const file = resolve(assets, name)
            const out = await transform(readFileSync(file, 'utf8'), {
              minify: true,
              format: 'esm',
              target: 'es2022',
            })
            // Ship only the brotli payload; _headers declares Content-Encoding: br.
            writeFileSync(file, brotliCompressSync(Buffer.from(out.code), {
              params: { [constants.BROTLI_PARAM_QUALITY]: 11 },
            }))
          }
        },
      },
    ],
    server: {
      proxy: {
        // The Rust worker owns the whole /api/v1 surface in dev and prod.
        '/api/v1': { target: 'http://localhost:8788', changeOrigin: true },
      },
    },
  }
})
