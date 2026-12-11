import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'

export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: {
    proxy: {
      '/api/worker': { target: 'http://localhost:8787', changeOrigin: true, rewrite: (p) => p.replace(/^\/api\/worker/, '') },
      // Auth lives in the Rust worker (sampada-api-rust). Production routes
      // /api/v1/auth/* to it on the custom domain; in dev this proxy sends
      // the same path to the local Rust worker on :8788.
      '/api/v1/auth': { target: 'http://localhost:8788', changeOrigin: true },
    },
  },
})
