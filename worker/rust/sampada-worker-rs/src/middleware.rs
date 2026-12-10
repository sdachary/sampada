//! Helpers replacing framework middleware (worker::Router has no middleware chain).

use worker::{Method, Request, Response};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_origin_header;

/// Reject cross-origin unsafe requests unless the Origin is allow-listed.
pub fn check_origin(req: &Request, state: &AppState) -> AppResult<()> {
    if matches!(req.method(), Method::Get | Method::Head | Method::Options) {
        return Ok(());
    }

    let Some(origin) = get_origin_header(req).0 else {
        // Non-browser clients (curl, server-to-server) send no Origin.
        return Ok(());
    };

    let allowed: Vec<&str> = state.config.allowed_origins.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    let host = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
        .and_then(|s| s.split('/').next())
        .unwrap_or(&origin);

    let ok = allowed.contains(&origin.as_str()) || host == "localhost" || host.ends_with(".localhost");
    if ok { Ok(()) } else { Err(AppError::Forbidden("Cross-origin request rejected".to_string())) }
}

/// Cloudflare Turnstile check. Fails closed in production when the secret or
/// token is missing; in development a missing secret is allowed (TS parity).
pub async fn turnstile_passes(state: &AppState, token: Option<&str>, client_ip: Option<&str>) -> AppResult<bool> {
    let Some(secret) = state.config.turnstile_secret_key.as_deref() else {
        return Ok(state.config.environment != "production");
    };
    let Some(token) = token.filter(|t| !t.is_empty()) else {
        return Ok(false);
    };

    let mut pairs = vec![("secret", secret), ("response", token)];
    if let Some(ip) = client_ip.filter(|ip| !ip.is_empty()) {
        pairs.push(("remoteip", ip));
    }

    let result = crate::http::post_form(
        "https://challenges.cloudflare.com/turnstile/v0/siteverify",
        &pairs,
    )
    .await?;
    Ok(result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false)
        && result.get("text").and_then(|v| v.as_str())
            .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
            .and_then(|v| v.get("success").and_then(|s| s.as_bool()))
            .unwrap_or(false))
}

/// Attach CORS headers to a response. Credentialed requests need an explicit origin.
pub fn with_cors(mut response: Response, origin: Option<&str>) -> Response {
    let headers = response.headers_mut();
    if let Some(origin) = origin {
        let _ = headers.set("Access-Control-Allow-Origin", origin);
        let _ = headers.set("Access-Control-Allow-Credentials", "true");
        let _ = headers.set("Vary", "Origin");
    }
    let _ = headers.set("Access-Control-Allow-Methods", "GET, POST, PUT, PATCH, DELETE, OPTIONS");
    let _ = headers.set("Access-Control-Allow-Headers", "Content-Type, Authorization, Origin");
    response
}
