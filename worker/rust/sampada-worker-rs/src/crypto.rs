//! Cryptographic utilities.

use sha2::{Sha256, Digest};
use rand::{Rng, RngCore};
use serde_json::Value;
use chrono::NaiveDate;

/// Hex-encode a byte slice (avoids pulling in an extra crate for 3 call sites).
pub fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

/// Coerce a serde_json::Value to a decimal (f64), returning None for null/undefined.
pub fn cast_decimal(v: Option<Value>) -> Option<f64> {
    match v {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => s.parse().ok(),
        _ => None,
    }
}

/// Coerce a serde_json::Value to a date string (YYYY-MM-DD), returning None for null/undefined or unparseable.
pub fn cast_date(v: Option<Value>) -> Option<String> {
    match v {
        Some(Value::String(s)) => {
            let s = s.trim();
            if s.is_empty() { return None; }
            NaiveDate::parse_from_str(s, "%Y-%m-%d").ok().map(|d| d.to_string())
        }
        Some(Value::Null) => None,
        _ => None,
    }
}

/// Coerce a serde_json::Value to boolean (Rails-like: true/'true'/1/'1' -> true).
pub fn cast_boolean_like(v: Option<Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => b,
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0) != 0,
        Some(Value::String(s)) => s == "true" || s == "1",
        _ => false,
    }
}

/// Ruby String#to_i: leading integer prefix, everything else -> 0.
pub fn ruby_to_i(s: &str) -> i64 {
    let s = s.trim_start();
    let mut end = 0;
    let bytes = s.as_bytes();
    if end < bytes.len() && (bytes[end] == b'+' || bytes[end] == b'-') {
        end += 1;
    }
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end == 0 || (end == 1 && (bytes[0] == b'+' || bytes[0] == b'-')) {
        0
    } else {
        s[..end].parse().unwrap_or(0)
    }
}

/// Generate a random token (32 bytes, hex encoded).
pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    hex_encode(&bytes)
}

/// Compute SHA-256 hex digest of a string.
pub fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex_encode(&hasher.finalize())
}

/// Synchronous SHA-256 hex digest (alias for sha256_hex).
pub fn sha256_hex_sync(input: &str) -> String {
    sha256_hex(input)
}

/// Generate a random UUID v4.
pub fn random_uuid() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Session TTL in seconds (30 days).
pub const SESSION_TTL_SECONDS: u64 = 30 * 24 * 60 * 60;

/// Cookie name for the session.
///
/// Same name as the TypeScript worker (`worker/src/session.ts`): the SPA signs
/// in here but every other API route still runs on the Hono Worker, and that
/// worker's `requireAuth` looks the session up under this exact name.
pub const SESSION_COOKIE_NAME: &str = "sampada_session";

/// Cookie settings for the session cookie.
pub fn session_cookie_options(origin: Option<&str>) -> (String, String) {
    // SameSite=Lax, like the TypeScript worker: the SPA and the API are
    // same-site (sampada.vayalabs.in), and Lax is all a same-site call needs.
    let secure = origin.map(|o| o.starts_with("https://")).unwrap_or(true);

    let cookie_name = SESSION_COOKIE_NAME;
    let cookie_attrs = format!(
        "HttpOnly; Path=/; SameSite=Lax; Max-Age={}{}",
        SESSION_TTL_SECONDS,
        if secure { "; Secure" } else { "" }
    );

    (cookie_name.to_string(), cookie_attrs)
}

/// Clear session cookie (for logout).
pub fn clear_session_cookie() -> (String, String) {
    (SESSION_COOKIE_NAME.to_string(), "HttpOnly; Path=/; SameSite=Lax; Max-Age=0; Secure".to_string())
}

/// Generate a random OTP code (6 digits).
pub fn generate_otp_code() -> String {
    format!("{:06}", rand::rng().random_range(0..1_000_000u32))
}

/// Hash an OTP code with email as salt.
pub fn otp_hash(email: &str, code: &str) -> String {
    sha256_hex(&format!("{}:{}", email.to_lowercase(), code))
}

/// Check if an OTP has expired.
pub fn otp_expired(expires_at: &str) -> bool {
    chrono::DateTime::parse_from_rfc3339(expires_at)
        .map(|dt| dt.timestamp() <= chrono::Utc::now().timestamp())
        .unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The session cookie is the contract between this worker and the
    /// TypeScript worker that still serves every other API route: same name,
    /// same flags, or the app routes reject a session this worker issued.
    #[test]
    fn session_cookie_matches_the_typescript_worker() {
        let (name, attrs) = session_cookie_options(Some("https://sampada.vayalabs.in"));
        assert_eq!(name, "sampada_session");
        assert!(attrs.contains("HttpOnly"), "{}", attrs);
        assert!(attrs.contains("Path=/"), "{}", attrs);
        assert!(attrs.contains("SameSite=Lax"), "{}", attrs);
        assert!(attrs.contains("Secure"), "{}", attrs);

        let (clear_name, clear_attrs) = clear_session_cookie();
        assert_eq!(clear_name, "sampada_session");
        assert!(clear_attrs.contains("Max-Age=0"), "{}", clear_attrs);
    }

    /// A credential ID is random bytes: it must round-trip through the
    /// `webauthn_id` column without the lossy UTF-8 replacement.
    #[test]
    fn hex_encoding_is_lossless() {
        let bytes = [0x00, 0xff, 0xfe, 0x80, 0x41];
        assert_eq!(hex_encode(&bytes), "00fffe8041");
    }
}
