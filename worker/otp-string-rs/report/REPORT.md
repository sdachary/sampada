## `otp-string-rs` in Rust

![otp-string-rs report card](card.svg)

| | |
| --- | --- |
| Unit | `src/otp.ts` (TypeScript/JavaScript) |
| Comparison | exact |
| Recorded cases matched | 247 / 247 |
| Speedup, call included | 1.1x (geometric mean) |
| Fallback to the original | 0.0% (0 of 247 recorded cases) |
| Switched on | on |
| End state | not chosen |

| Function | Cases | Original per call | Rust per call | Speedup |
| --- | ---: | ---: | ---: | ---: |
| `otpHash` | 247 | 2.4 µs | 2.1 µs | 1.1x |

### Kept in TypeScript/JavaScript

| Export | Where | Reason |
| --- | --- | --- |
| `generateOtpCode` | `src/otp.ts:7` | non-deterministic — the only caller passes no args, so it takes the random branch; a gate cannot replay a random code |
| `otpExpired` | `src/otp.ts:16` | needs V8's legacy date parser (new Date(string)) — a Rust port would mean reimplementing V8's dateparser.cc |

Measured with `rust-anything report` on Intel(R) Core(TM) i5-10210U CPU @ 1.60GHz, 8 cores, Linux: `diff` replays every recorded case, `bench` times them on both sides as callers call them. Reproduce: `rust-anything diff` and `rust-anything bench` in the crate folder.
