//! JS bindings for `src/crypto.ts`: generated from the signatures in `port.rs` by rust-anything.
//! Regenerate with `rust-anything refresh` after changing them.

use wasm_bindgen::prelude::*;

pub mod js;
pub mod port;
pub mod utf16;

/// `decryptString`.
async fn decrypt_string_inner(payload: String, key_bytes: String) -> Result<String, String> {
    let key_bytes = crate::js::from_json(&key_bytes)?;
    let out = port::decrypt_string(payload, key_bytes).await?;
    Ok(out)
}

#[wasm_bindgen(js_name = "decryptString")]
pub async fn decrypt_string(payload: String, key_bytes: String) -> Result<String, JsError> {
    decrypt_string_inner(payload, key_bytes)
        .await
        .map_err(|e| JsError::new(&e))
}
