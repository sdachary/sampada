//! The Rust port of `src/otp.ts` — `otpHash`.
//!
//! Behavior matches the original: SHA-256 over `email.trim().toLowerCase() + ":" + code`,
//! hex encoded, lower case, two digits per byte.
//!
//! Two JS details are load-bearing and are **not** Rust's defaults. Both change the bytes
//! that are hashed, so both change the digest:
//!
//! * `String.prototype.trim` trims U+FEFF (BOM) and does **not** trim U+0085 (NEL).
//!   Rust's `char::is_whitespace` is the Unicode White_Space property, which is the other
//!   way round. A different set trims a different byte.
//! * `String.prototype.toLowerCase` is the Unicode Default Case Conversion, which
//!   **does** apply the Final_Sigma condition: a trailing capital sigma lowercases to
//!   U+03C2. Rust's `str::to_lowercase` applies it too; the per-character
//!   `char::to_lowercase` does not, and gives U+03C3 instead.

#![forbid(unsafe_code)]

use sha2::{Digest, Sha256};
use std::fmt::Write;

/// JS `String.prototype.trim`: the WhiteSpace and LineTerminator sets.
fn is_js_whitespace(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

/// JS `String.prototype.trim`.
fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_whitespace)
}

/// Port of `otpHash` (`src/otp.ts:12`).
pub async fn otp_hash(email: String, code: String) -> Result<String, String> {
    let input = format!("{}:{}", js_trim(&email).to_lowercase(), code);
    let digest = Sha256::digest(input.as_bytes());
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_what_js_trims() {
        // U+FEFF is whitespace to JS and not to Rust.
        assert_eq!(js_trim("\u{feff}a@b.com \u{feff}"), "a@b.com");
        // U+0085 is whitespace to Rust and not to JS.
        assert_eq!(js_trim("\u{85}a"), "\u{85}a");
        // The ordinary ones.
        assert_eq!(js_trim(" \t\n\r\u{a0}a\u{3000}"), "a");
    }

    #[test]
    fn lowercases_with_the_final_sigma_condition() {
        // JS's `toLowerCase` applies the Final_Sigma condition: a trailing capital sigma
        // becomes U+03C2. Rust's `str::to_lowercase` does the same; the per-character
        // `char::to_lowercase` does not, and gives U+03C3.
        assert_eq!("ΑΣ".to_lowercase(), "ας");
        assert_eq!("ΟΔΟΣ".to_lowercase(), "οδος");
        // The character whose mapping expands to two code points.
        assert_eq!("İ".to_lowercase(), "i\u{307}");
    }
}
