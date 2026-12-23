## `session-string-rs` in Rust

![session-string-rs report card](card.svg)

| | |
| --- | --- |
| Unit | `src/session.ts` (TypeScript/JavaScript) |
| Comparison | exact |
| Recorded cases matched | 713 / 713 |
| Speedup, call included | 2.7x (geometric mean) |
| Fallback to the original | 0.0% (0 of 713 recorded cases) |
| Switched on | on |
| End state | not chosen |

| Function | Cases | Original per call | Rust per call | Speedup |
| --- | ---: | ---: | ---: | ---: |
| `sha256Hex` | 234 | 25.6 µs | 3.3 µs | 7.7x |
| `sessionCookieFlags` | 243 | 8.5 µs | 887 ns | 9.5x |
| `readSessionToken` | 236 | 177 ns | 662 ns | 3.7x slower |

### Kept in TypeScript/JavaScript

| Export | Where | Reason |
| --- | --- | --- |
| `randomToken` | `src/session.ts:19` | non-deterministic — a gate cannot replay a random token |
| `sessionCookieHeader` | `src/session.ts:45` | trivial wrapper — it calls sessionCookieFlags, which is ported, so it already reaches the Rust one |
| `clearSessionCookieHeader` | `src/session.ts:49` | a constant string — nothing to port |

Measured with `rust-anything report` on Intel(R) Core(TM) i5-10210U CPU @ 1.60GHz, 8 cores, Linux: `diff` replays every recorded case, `bench` times them on both sides as callers call them. Reproduce: `rust-anything diff` and `rust-anything bench` in the crate folder.
