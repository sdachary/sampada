// Cloudflare Workers entry for the Rust worker.
//
// wasm-bindgen's bundler glue imports the .wasm as a WebAssembly.Module
// (Cloudflare compiles it ahead of time), so we instantiate it here and hand
// the exports back to the glue before calling the exported fetch handler.
import * as glue from './sampada_worker_rs_bg.js';
import * as workerSys from './snippets/worker-sys-3e78a6307044c773/inline0.js';
import wasmModule from './sampada_worker_rs_bg.wasm';

const instance = new WebAssembly.Instance(wasmModule, {
  './sampada_worker_rs_bg.js': glue,
  './snippets/worker-sys-3e78a6307044c773/inline0.js': workerSys,
});
glue.__wbg_set_wasm(instance.exports);
instance.exports.__wbindgen_start();

export const fetch = glue.fetch;
export default { fetch };
