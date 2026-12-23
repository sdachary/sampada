//! JS bindings for `src/otp.ts`: generated from the signatures in `port.rs` by rust-anything.
//! Regenerate with `rust-anything refresh` after changing them.

use wasm_bindgen::prelude::*;

pub mod port;
pub mod utf16;

/// `otpHash`.
async fn otp_hash_inner(email: String, code: String) -> Result<String, String> {
    let out = port::otp_hash(email, code).await?;
    Ok(out)
}

#[wasm_bindgen(js_name = "otpHash")]
pub async fn otp_hash(email: String, code: String) -> Result<String, JsError> {
    otp_hash_inner(email, code)
        .await
        .map_err(|e| JsError::new(&e))
}
