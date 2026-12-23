//! The Rust port of `src/crypto.ts` — `decryptString`.
//!
//! Behavior matches the original: `v1:` prefix, base64 decode, first 12 bytes are the IV,
//! rest is AES-GCM ciphertext+tag, decrypt with the 32-byte key, UTF-8 decode.

#![forbid(unsafe_code)]

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};

/// Decode a `serde_json::Value` key into 32 bytes. The driver passes `{"$bytes": [...]}`.
fn key_from_value(v: &serde_json::Value) -> Result<[u8; 32], String> {
    let arr = v
        .get("$bytes")
        .and_then(|x| x.as_array())
        .ok_or_else(|| "key_bytes is not a byte array".to_string())?;
    if arr.len() != 32 {
        return Err(format!("key must be 32 bytes (got {})", arr.len()));
    }
    let mut key = [0u8; 32];
    for (i, b) in arr.iter().enumerate() {
        key[i] = b.as_u64().unwrap_or(0) as u8;
    }
    Ok(key)
}

/// Minimal base64 decoder (standard alphabet, with padding), matching JS `atob`.
fn b64decode(s: &str) -> Result<Vec<u8>, String> {
    const ALPHA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    fn val(c: u8) -> Option<u8> {
        ALPHA.iter().position(|&x| x == c).map(|p| p as u8)
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    let mut i = 0;
    while i < bytes.len() {
        let c0 = bytes[i];
        if c0 == b'=' {
            break;
        }
        let v0 =
            val(c0).ok_or_else(|| "Invalid encrypted payload: not valid base64.".to_string())?;
        let c1 = bytes.get(i + 1).copied().unwrap_or(b'=');
        let v1 = if c1 == b'=' {
            0
        } else {
            val(c1).ok_or_else(|| "Invalid encrypted payload: not valid base64.".to_string())?
        };
        let c2 = bytes.get(i + 2).copied().unwrap_or(b'=');
        let v2 = if c2 == b'=' {
            0
        } else {
            val(c2).ok_or_else(|| "Invalid encrypted payload: not valid base64.".to_string())?
        };
        let c3 = bytes.get(i + 3).copied().unwrap_or(b'=');
        let v3 = if c3 == b'=' {
            0
        } else {
            val(c3).ok_or_else(|| "Invalid encrypted payload: not valid base64.".to_string())?
        };
        out.push((v0 << 2) | (v1 >> 4));
        if c2 != b'=' {
            out.push((v1 << 4) | (v2 >> 2));
        }
        if c3 != b'=' {
            out.push((v2 << 6) | v3);
        }
        i += 4;
    }
    Ok(out)
}

/// Port of `decryptString` (`src/crypto.ts:52`).
pub async fn decrypt_string(
    payload: String,
    key_bytes: serde_json::Value,
) -> Result<String, String> {
    const PREFIX: &str = "v1:";
    const IV_LEN: usize = 12;

    if !payload.starts_with(PREFIX) {
        return Err(format!(
            "Invalid encrypted payload: missing \"{}\" prefix.",
            PREFIX
        ));
    }

    let bytes = b64decode(&payload[PREFIX.len()..])?;
    if bytes.len() <= IV_LEN {
        return Err("Invalid encrypted payload: too short.".to_string());
    }

    let key = key_from_value(&key_bytes)?;
    let iv = &bytes[..IV_LEN];
    let ciphertext = &bytes[IV_LEN..];

    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|_| "Decryption failed: wrong key or tampered payload.".to_string())?;
    let nonce = Nonce::from_slice(iv);
    let plaintext = cipher
        .decrypt(nonce, ciphertext)
        .map_err(|_| "Decryption failed: wrong key or tampered payload.".to_string())?;

    String::from_utf8(plaintext)
        .map_err(|_| "Decryption failed: wrong key or tampered payload.".to_string())
}
