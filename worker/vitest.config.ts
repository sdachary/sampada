import { defineConfig } from 'vitest/config';
import { fileURLToPath } from 'node:url';

// wrangler serves imported .html files as text via the rules entry in
// wrangler.toml; vitest has no loader for .html, so pre-transform imports
// to a plain string export. Mirrors the worker behavior in tests.
export default defineConfig({
  plugins: [
    {
      name: 'html-as-text',
      transform(code, id) {
        if (id.endsWith('.html')) return `export default ${JSON.stringify(code)};`;
        return null;
      },
    },
  ],
  resolve: {
    alias: [
      {
        // The Workers wasm (worker/rust/*/web/) is built by
        // scripts/build-rust-web.sh and is not committed: it needs Rust, and
        // the test run does not. The imports in src/rust/workers.ts point
        // here instead; the parity test loads the real glue from disk.
        find: /^\.\.\/\.\.\/rust\/[^/]+\/web\/[^/]+_bg\.(js|wasm)$/,
        replacement: fileURLToPath(new URL('./vitest.wasm-stub.ts', import.meta.url)),
      },
    ],
  },
});
