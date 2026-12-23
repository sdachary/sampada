//! Minimal outbound HTTP for WASM Workers (no reqwest/hyper/tokio here).

use worker::wasm_bindgen::prelude::*;
use crate::error::AppResult;

#[wasm_bindgen(inline_js = r#"
export async function postRequest(url, headersJson, body) {
  try {
    const res = await fetch(url, {
      method: 'POST',
      headers: JSON.parse(headersJson),
      body,
      signal: AbortSignal.timeout(10000),
    });
    const text = await res.text();
    return JSON.stringify({ ok: res.ok, status: res.status, text });
  } catch (e) {
    return JSON.stringify({ ok: false, status: 0, text: '', error: String(e) });
  }
}
"#)]
extern "C" {
    #[wasm_bindgen(js_name = postRequest)]
    async fn post_request(url: &str, headers_json: &str, body: &str) -> String;
}

/// POST and return `{ ok, status, text }` as JSON.
pub async fn post(url: &str, headers: serde_json::Value, body: &str) -> AppResult<serde_json::Value> {
    let headers_json = serde_json::to_string(&headers)?;
    let raw = post_request(url, &headers_json, body).await;
    let result: serde_json::Value = serde_json::from_str(&raw)?;
    if !result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        worker::console_error!("outbound POST failed: {}", raw);
    }
    Ok(result)
}

/// POST JSON with a Bearer token (Resend-style); returns whether it was 2xx.
pub async fn post_json_bearer(url: &str, token: &str, body: serde_json::Value) -> AppResult<bool> {
    let headers = serde_json::json!({
        "Authorization": format!("Bearer {}", token),
        "Content-Type": "application/json",
    });
    let result = post(url, headers, &body.to_string()).await?;
    Ok(result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false))
}

/// POST URL-encoded form data (Turnstile-style); returns the JSON response.
pub async fn post_form(url: &str, pairs: &[(&str, &str)]) -> AppResult<serde_json::Value> {
    let fields: Vec<String> = pairs
        .iter()
        .map(|(key, value)| format!("{}={}", url_encode(key), url_encode(value)))
        .collect();
    let headers = serde_json::json!({ "Content-Type": "application/x-www-form-urlencoded" });
    post(url, headers, &fields.join("&")).await
}

/// Minimal percent-encoding: unreserved bytes pass through, everything else is hex.
fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{:02X}", byte)),
        }
    }
    out
}
