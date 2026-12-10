//! Health check endpoint.

use worker::*;
use serde_json::json;

/// Health check endpoint — returns which Rust ports are loaded.
pub async fn health_check() -> Response {
    Response::from_json(&json!({
        "status": "ok",
        "service": "sampada-api",
        "rust": ["otp", "session", "crypto"]
    })).unwrap()
}