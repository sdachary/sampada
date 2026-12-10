//! Cryptographic utilities.

use sha2::{Sha256, Digest};
use rand::{Rng, RngCore};

/// Hex-encode a byte slice (avoids pulling in an extra crate for 3 call sites).
fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{:02x}", b));
    }
    out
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
pub const SESSION_COOKIE_NAME: &str = "session";

/// Cookie settings for the session cookie.
pub fn session_cookie_options(origin: Option<&str>) -> (String, String) {
    let secure = origin.map(|o| o.starts_with("https://")).unwrap_or(true);
    let same_site = if secure { "None" } else { "Lax" };

    let cookie_name = SESSION_COOKIE_NAME;
    let cookie_attrs = format!(
        "Secure; HttpOnly; SameSite={}; Path=/; Max-Age={}",
        same_site, SESSION_TTL_SECONDS
    );

    (cookie_name.to_string(), cookie_attrs)
}

/// Clear session cookie (for logout).
pub fn clear_session_cookie() -> (String, String) {
    (SESSION_COOKIE_NAME.to_string(), "Secure; HttpOnly; SameSite=None; Path=/; Max-Age=0".to_string())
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
