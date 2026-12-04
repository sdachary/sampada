// Stands in for the Workers wasm in the test run.
//
// The wasm-bindgen "bundler" output the Workers runtime loads is built by
// `scripts/build-rust-web.sh` and is not committed: it needs Rust, and the
// test run does not. `src/rust/workers.ts` imports it, so the import is
// pointed here instead (see `vitest.config.ts`). The parity test loads the
// real glue from disk.
export default undefined as unknown as WebAssembly.Module;

export function __wbg_set_wasm(): void {
  throw new Error('the Workers wasm is not built in the test run');
}
