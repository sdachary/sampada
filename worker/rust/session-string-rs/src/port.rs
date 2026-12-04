//! The Rust port of `src/session.ts` — `sha256Hex`, `sessionCookieFlags`, `readSessionToken`.
//!
//! Behavior matches the original. Two JS details are load-bearing and are **not** Rust's
//! defaults: `String.prototype.trim` trims U+FEFF (BOM) and does **not** trim U+0085 (NEL),
//! while Rust's `char::is_whitespace` is the Unicode White_Space property — the other way
//! round.
//!
//! `sessionCookieFlags` reads the protocol and the host of a URL exactly as `new URL` does,
//! so it uses the `url` crate — the same WHATWG URL Standard `new URL` implements. The
//! original's `try`/`catch` is the other half: `new URL` throws on anything that is not an
//! absolute URL, and the original keeps `Secure` in that case.

#![forbid(unsafe_code)]

use sha2::{Digest, Sha256};
use std::fmt::Write;
use url::Url;

/// `SESSION_COOKIE` (`src/session.ts:4`).
const SESSION_COOKIE: &str = "sampada_session";

/// `SESSION_TTL_SECONDS` (`src/session.ts:5`).
const SESSION_TTL_SECONDS: u32 = 60 * 60 * 24 * 30;

/// JS `String.prototype.trim`: the WhiteSpace and LineTerminator sets.
fn is_js_whitespace(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

/// JS `String.prototype.trim`.
fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_whitespace)
}

/// Port of `sha256Hex` (`src/session.ts:27`).
pub async fn sha256_hex(input: String) -> Result<String, String> {
    let digest = Sha256::digest(input.as_bytes());
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}

/// Port of `sessionCookieFlags` (`src/session.ts:35`).
pub fn session_cookie_flags(url: Option<String>) -> Result<String, String> {
    // `new URL(url || '')` throws on anything that is not an absolute URL — including
    // `''`, `null` and `undefined`, which become `''`. The original catches that and
    // keeps `secure = true`.
    let secure = match url.as_deref().map(Url::parse) {
        Some(Ok(parsed)) => {
            let is_http = parsed.scheme() == "http";
            let host = parsed.host_str().unwrap_or("");
            // The original's `/(^|\.)localhost$/` on the hostname.
            let is_localhost = host == "localhost" || host.ends_with(".localhost");
            !is_http || !is_localhost
        }
        _ => true,
    };
    let mut flags = format!("HttpOnly; Path=/; SameSite=Lax; Max-Age={SESSION_TTL_SECONDS}");
    if secure {
        flags.push_str("; Secure");
    }
    Ok(flags)
}

/// Port of `readSessionToken` (`src/session.ts:53`).
///
/// The result is a `serde_json::Value` because the original returns `string | null`, and
/// `null` is not `undefined`: a wasm `Option<String>` would reach JS as `undefined`.
pub fn read_session_token(cookie_header: Option<String>) -> Result<serde_json::Value, String> {
    let Some(header) = cookie_header else {
        return Ok(serde_json::Value::Null);
    };
    if header.is_empty() {
        return Ok(serde_json::Value::Null);
    }
    for part in header.split(';') {
        // The original's `part.indexOf('=')`: the first `=`, and a part without one is
        // skipped.
        let Some(idx) = part.find('=') else {
            continue;
        };
        if js_trim(&part[..idx]) == SESSION_COOKIE {
            return Ok(serde_json::Value::String(
                js_trim(&part[idx + 1..]).to_string(),
            ));
        }
    }
    Ok(serde_json::Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_what_js_trims() {
        assert_eq!(
            js_trim("\u{feff}sampada_session \u{feff}"),
            "sampada_session"
        );
        assert_eq!(js_trim("\u{85}x"), "\u{85}x");
        assert_eq!(js_trim(" \t\n\r\u{a0}x\u{3000}"), "x");
    }

    #[test]
    fn finds_the_session_cookie() {
        let token = |header: &str| {
            read_session_token(Some(header.into()))
                .unwrap()
                .as_str()
                .map(str::to_string)
        };
        assert_eq!(
            token("foo=bar; sampada_session=tok123").as_deref(),
            Some("tok123")
        );
        // The value may itself contain `=`.
        assert_eq!(token("sampada_session=a=b").as_deref(), Some("a=b"));
        // The name and the value are trimmed.
        assert_eq!(token(" sampada_session = y ").as_deref(), Some("y"));
        // The first match wins.
        assert_eq!(
            token("sampada_session=a; sampada_session=b").as_deref(),
            Some("a")
        );
        // The name is case-sensitive.
        assert_eq!(token("SAMPADA_SESSION=x"), None);
        assert_eq!(token("foo=bar"), None);
        assert_eq!(
            read_session_token(None).unwrap(),
            serde_json::Value::Null,
            "the original returns null, not undefined"
        );
    }

    #[test]
    fn drops_secure_only_off_localhost_http() {
        let flags = |url: Option<&str>| session_cookie_flags(url.map(str::to_string)).unwrap();
        assert!(!flags(Some("http://localhost:8787")).contains("Secure"));
        assert!(!flags(Some("http://sub.localhost")).contains("Secure"));
        assert!(flags(Some("https://localhost")).contains("Secure"));
        assert!(flags(Some("http://example.com")).contains("Secure"));
        assert!(flags(Some("http://localhost.")).contains("Secure"));
        assert!(flags(None).contains("Secure"));
    }
}
