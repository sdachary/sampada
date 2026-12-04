// The Workers build and the Node build are two glue styles over one Rust
// source: the gate checks the Node one, and the Worker in production runs
// the Workers one. This checks that the two answer the same, so the Rust
// that ships is the Rust the gate passed.
//
// Run it after both builds:
//   (cd rust/<crate> && rust-anything build .)   # the nodejs glue
//   npm run build:rust                            # the Workers glue
import { existsSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const require = createRequire(import.meta.url);
const rustDir = join(dirname(fileURLToPath(import.meta.url)), '..', 'rust');

const crates = [
  { dir: 'otp-string-rs', lib: 'otp_string_rs' },
  { dir: 'session-string-rs', lib: 'session_string_rs' },
  { dir: 'decrypt-string-rs', lib: 'decrypt_string_rs' },
];

/** The Workers glue: a `.wasm` import in Workers is a compiled module. */
async function loadWorkers(crate) {
  const dir = join(rustDir, crate.dir, 'web');
  const glue = await import(pathToFileURL(join(dir, `${crate.lib}_bg.js`)).href);
  const module = new WebAssembly.Module(readFileSync(join(dir, `${crate.lib}_bg.wasm`)));
  const instance = new WebAssembly.Instance(module, { [`./${crate.lib}_bg.js`]: glue });
  glue.__wbg_set_wasm(instance.exports);
  instance.exports.__wbindgen_start();
  return glue;
}

/** The Node glue: the same Rust, loaded the way the tool's bridge loads it. */
function loadNode(crate) {
  return require(join(rustDir, crate.dir, 'pkg', `${crate.lib}.js`));
}

const missing = [];
for (const crate of crates) {
  for (const [what, file] of [
    ['nodejs glue', join(rustDir, crate.dir, 'pkg', `${crate.lib}.js`)],
    ['Workers glue', join(rustDir, crate.dir, 'web', `${crate.lib}_bg.js`)],
    ['Workers wasm', join(rustDir, crate.dir, 'web', `${crate.lib}_bg.wasm`)],
  ]) {
    if (!existsSync(file)) missing.push(`${crate.dir}: ${what} (${file})`);
  }
}
if (missing.length) {
  console.error('The Rust builds are not there:\n  ' + missing.join('\n  '));
  console.error('Run `rust-anything build .` in each crate, then `npm run build:rust`.');
  process.exit(1);
}

/** One call, both builds, and the same answer — or a difference worth seeing. */
async function same(crate, fn, args, label) {
  const workers = await crate.workers[fn](...args);
  const node = await crate.node[fn](...args);
  const a = JSON.stringify(workers);
  const b = JSON.stringify(node);
  if (a !== b) {
    console.error(`DIFFERENT — ${crate.dir}.${fn}(${label})`);
    console.error(`  Workers: ${a}`);
    console.error(`  Node:    ${b}`);
    return false;
  }
  console.log(`same — ${crate.dir}.${fn}(${label}) = ${a}`);
  return true;
}

let ok = true;

const otp = { dir: 'otp-string-rs', lib: 'otp_string_rs' };
otp.node = loadNode(otp);
otp.workers = await loadWorkers(otp);
for (const [email, code] of [
  ['a@b.com', '123456'],
  ['  A@B.COM  ', '123456'],
  ['ékey@example.com', '000042'],
  ['', ''],
]) {
  ok = (await same(otp, 'otpHash', [email, code], JSON.stringify([email, code]))) && ok;
}

const session = { dir: 'session-string-rs', lib: 'session_string_rs' };
session.node = loadNode(session);
session.workers = await loadWorkers(session);
for (const input of ['', 'abc', 'sampada', 'ékey']) {
  ok = (await same(session, 'sha256Hex', [input], JSON.stringify(input))) && ok;
}
for (const url of [undefined, null, 'http://localhost:8787', 'https://sampada.vayalabs.in', 'not a url']) {
  ok = (await same(session, 'sessionCookieFlags', [url], String(url))) && ok;
}
for (const header of [undefined, null, '', 'foo=bar; sampada_session=tok123', 'sampada_session=a=b']) {
  ok = (await same(session, 'readSessionToken', [header], JSON.stringify(header))) && ok;
}

const decrypt = { dir: 'decrypt-string-rs', lib: 'decrypt_string_rs' };
decrypt.node = loadNode(decrypt);
decrypt.workers = await loadWorkers(decrypt);
// Encrypt with WebCrypto, the way src/crypto.ts does, and decrypt with both.
const key = await crypto.subtle.importKey(
  'raw',
  new Uint8Array(32).fill(7),
  'AES-GCM',
  false,
  ['encrypt'],
);
const iv = crypto.getRandomValues(new Uint8Array(12));
const ciphertext = new Uint8Array(
  await crypto.subtle.encrypt({ name: 'AES-GCM', iv }, key, new TextEncoder().encode('hello')),
);
// The payload is standard base64, the way src/crypto.ts writes it.
const payload = 'v1:' + btoa(String.fromCharCode(...iv, ...ciphertext));
const keyJson = JSON.stringify({ $bytes: Array.from(new Uint8Array(32).fill(7)) });
ok = (await same(decrypt, 'decryptString', [payload, keyJson], 'a real payload')) && ok;

console.log(ok ? '\nThe Workers build and the Node build agree.' : '\nThey do not agree.');
process.exit(ok ? 0 : 1);
