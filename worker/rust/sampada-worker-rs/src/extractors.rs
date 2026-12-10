//! Request helpers replacing framework extractors (worker has no axum extractors).

use worker::{Request, Headers};
use crate::state::AppState;
use crate::error::AppResult;

/// Authenticated user resolved from the session cookie.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AuthUser {
    pub id: String,
    pub email: String,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub avatar_url: Option<String>,
    pub onboarded: Option<bool>,
    pub theme: Option<String>,
    pub currency: Option<String>,
    pub timezone: Option<String>,
}

impl AuthUser {
    pub fn full_name(&self) -> Option<String> {
        match (&self.first_name, &self.last_name) {
            (Some(f), Some(l)) => Some(format!("{} {}", f, l)),
            (Some(f), None) => Some(f.clone()),
            (None, Some(l)) => Some(l.clone()),
            (None, None) => None,
        }
    }
}

#[derive(sqlx::FromRow)]
struct SessionUserRow {
    id: String,
    email: String,
    first_name: Option<String>,
    last_name: Option<String>,
    avatar_url: Option<String>,
    onboarded: i64,
    theme: Option<String>,
    currency: Option<String>,
    timezone: Option<String>,
    expires_at: String,
    revoked_at: Option<String>,
}

/// Read a cookie value from the `Cookie` header.
pub fn cookie_value(headers: &Headers, name: &str) -> Option<String> {
    let raw = headers.get("cookie").ok().flatten()?;
    let prefix = format!("{}=", name);
    raw.split(';')
        .map(str::trim)
        .find_map(|c| c.strip_prefix(&prefix).map(str::to_string))
}

/// Resolve the authenticated user from the session cookie.
pub async fn get_auth_user(req: &Request, app_state: &AppState) -> AppResult<AuthUser> {
    let token = cookie_value(req.headers(), "session")
        .ok_or_else(|| crate::error::AppError::Unauthorized("No session cookie".to_string()))?;
    let token_hash = crate::crypto::sha256_hex_sync(&token);

    let row = sqlx::query_as::<_, SessionUserRow>(
        r#"
        SELECT u.id, u.email, u.first_name, u.last_name, u.avatar_url,
               u.onboarded, u.theme, u.currency, u.timezone,
               s.expires_at, s.revoked_at
        FROM sessions s
        JOIN users u ON u.id = s.user_id
        WHERE s.token = ?
        "#
    )
    .bind(token_hash)
    .fetch_optional(&app_state.db)
    .await?
    .ok_or_else(|| crate::error::AppError::Unauthorized("Session not found".to_string()))?;

    if row.revoked_at.is_some() {
        return Err(crate::error::AppError::Unauthorized("Session revoked".to_string()));
    }

    let expires_at = chrono::DateTime::parse_from_rfc3339(&row.expires_at)
        .map_err(|_| crate::error::AppError::Internal("Invalid expires_at format".to_string()))?;
    if expires_at.timestamp() <= chrono::Utc::now().timestamp() {
        return Err(crate::error::AppError::Unauthorized("Session expired".to_string()));
    }

    Ok(AuthUser {
        id: row.id,
        email: row.email,
        first_name: row.first_name,
        last_name: row.last_name,
        avatar_url: row.avatar_url,
        onboarded: Some(row.onboarded == 1),
        theme: row.theme,
        currency: row.currency,
        timezone: row.timezone,
    })
}

/// Client IP from the `CF-Connecting-IP` header.
pub struct ClientIp(pub String);

pub fn get_client_ip(req: &Request) -> ClientIp {
    ClientIp(
        req.headers()
            .get("cf-connecting-ip")
            .ok()
            .flatten()
            .unwrap_or_else(|| "unknown".to_string()),
    )
}

/// Origin header, when present.
pub struct OriginHeader(pub Option<String>);

pub fn get_origin_header(req: &Request) -> OriginHeader {
    OriginHeader(req.headers().get("origin").ok().flatten())
}
