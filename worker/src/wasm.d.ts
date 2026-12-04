// A `.wasm` import in Cloudflare Workers is a `WebAssembly.Module`, compiled
// ahead of time — not the bytes, and not an instance.
declare module '*.wasm' {
  const module: WebAssembly.Module;
  export default module;
}
