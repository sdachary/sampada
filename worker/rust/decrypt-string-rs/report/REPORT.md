## `decrypt-string-rs` in Rust

![decrypt-string-rs report card](card.svg)

| | |
| --- | --- |
| Unit | `src/crypto.ts` (TypeScript/JavaScript) |
| Comparison | exact |
| Recorded cases matched | 21 / 21 |
| Speedup, call included | 3.0x (geometric mean) |
| Fallback to the original | 0.0% (0 of 21 recorded cases) |
| Switched on | on |
| End state | not chosen |

| Function | Cases | Original per call | Rust per call | Speedup |
| --- | ---: | ---: | ---: | ---: |
| `decryptString` | 21 | 58.3 µs | 19.7 µs | 3.0x |

### Kept in TypeScript/JavaScript

| Export | Where | Reason |
| --- | --- | --- |
| `getKeyBytes` | `src/crypto.ts:19` | not hot in the profiled run; 'go' ports one function |
| `encryptString` | `src/crypto.ts:41` | not hot in the profiled run; 'go' ports one function |

Measured with `rust-anything report` on Intel(R) Core(TM) i5-10210U CPU @ 1.60GHz, 8 cores, Linux: `diff` replays every recorded case, `bench` times them on both sides as callers call them. Reproduce: `rust-anything diff` and `rust-anything bench` in the crate folder.
