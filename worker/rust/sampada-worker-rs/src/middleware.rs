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

    if !origin_allowed(&origin, &state.config.allowed_origins) {
        return Err(AppError::Forbidden("Cross-origin request rejected".to_string()));
    }
    Ok(())
}

/// Is this Origin allowed? The allow-list is exact; localhost is always fine.
pub fn origin_allowed(origin: &str, allowed: &str) -> bool {
    let allowed: Vec<&str> = allowed.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    // Authority without the port: `http://localhost:5173` is localhost.
    let host = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
        .and_then(|s| s.split('/').next())
        .unwrap_or(origin)
        .split(':')
        .next()
        .unwrap_or(origin);

    allowed.contains(&origin) || host == "localhost" || host.ends_with(".localhost")
}

/// The Turnstile decision that does not need the siteverify API.
///
/// `None` means "ask Cloudflare"; `Some(ok)` is the answer we already know.
/// Fails closed in production when the secret or the token is missing.
pub fn turnstile_gate(
    secret: Option<&str>,
    token: Option<&str>,
    production: bool,
) -> Option<bool> {
    match secret {
        None => Some(!production),
        Some(_) => match token.filter(|t| !t.is_empty()) {
            None => Some(false),
            Some(_) => None,
        },
    }
}

/// Cloudflare Turnstile check. Fails closed in production when the secret or
/// token is missing; in development a missing secret is allowed (TS parity).
pub async fn turnstile_passes(state: &AppState, token: Option<&str>, client_ip: Option<&str>) -> AppResult<bool> {
    let secret = state.config.turnstile_secret_key.as_deref();
    let production = state.config.environment == "production";
    if let Some(known) = turnstile_gate(secret, token, production) {
        return Ok(known);
    }
    let secret = secret.unwrap_or_default();
    let token = token.unwrap_or_default();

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_guard_allows_the_app_and_localhost_only() {
        let allowed = "https://sampada.vayalabs.in";
        assert!(origin_allowed("https://sampada.vayalabs.in", allowed));
        assert!(origin_allowed("http://localhost:5173", allowed));
        assert!(origin_allowed("http://app.localhost:5173", allowed));
        assert!(!origin_allowed("https://evil.example.com", allowed));
        assert!(!origin_allowed("https://sampada.vayalabs.in.evil.com", allowed));
    }
    #[test]
    fn turnstile_fails_closed_in_production_and_open_in_dev() {
        // No secret: development allows, production refuses.
        assert_eq!(turnstile_gate(None, None, false), Some(true));
        assert_eq!(turnstile_gate(None, None, true), Some(false));
        // A secret but no token: always refuses.
        assert_eq!(turnstile_gate(Some("s"), None, true), Some(false));
        assert_eq!(turnstile_gate(Some("s"), Some(""), true), Some(false));
        // A secret and a token: ask Cloudflare.
        assert_eq!(turnstile_gate(Some("s"), Some("t"), true), None);
    }
}
