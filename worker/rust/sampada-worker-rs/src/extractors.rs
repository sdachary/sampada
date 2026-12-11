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
    /// Null for users who have not onboarded — the TypeScript worker mapped
    /// null to null, not to false. Decoding it as a plain `i64` made every
    /// session read fail with a database error, so GET /api/v1/auth/me was a
    /// 500 for any user without a completed onboarding.
    onboarded: Option<i64>,
    theme: Option<String>,
    currency: Option<String>,
    timezone: Option<String>,
    expires_at: String,
    revoked_at: Option<String>,
}

/// Read a cookie value out of a raw `Cookie` header.
///
/// Takes the header as a string, not `Headers`: `worker::Headers` is a
/// wasm-bindgen type, so it cannot be built in a host test.
pub fn cookie_value(raw: Option<&str>, name: &str) -> Option<String> {
    let raw = raw?;
    let prefix = format!("{}=", name);
    raw.split(';')
        .map(str::trim)
        .find_map(|c| c.strip_prefix(&prefix).map(str::to_string))
}

/// The session token in a raw `Cookie` header.
///
/// The cookie name is the shared constant, not a literal: this worker issues
/// `sampada_session` (see `crypto::SESSION_COOKIE_NAME`) and the TypeScript
/// worker reads the same name, so a hardcoded name here is how the reader and
/// the issuer drift apart.
pub fn session_token_from(raw: Option<&str>) -> Option<String> {
    cookie_value(raw, crate::crypto::SESSION_COOKIE_NAME)
}

/// The session token from the request's `Cookie` header.
pub fn session_token(headers: &Headers) -> Option<String> {
    session_token_from(headers.get("cookie").ok().flatten().as_deref())
}

/// Resolve the authenticated user from the session cookie.
pub async fn get_auth_user(req: &Request, app_state: &AppState) -> AppResult<AuthUser> {
    let token = session_token(req.headers())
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

    Ok(auth_user_from_row(row))
}

/// Map a joined session+user row onto the API's user shape.
///
/// `onboarded` is null in the database for users who have not onboarded, and
/// the TypeScript worker mapped null to null rather than to false.
fn auth_user_from_row(row: SessionUserRow) -> AuthUser {
    AuthUser {
        id: row.id,
        email: row.email,
        first_name: row.first_name,
        last_name: row.last_name,
        avatar_url: row.avatar_url,
        onboarded: row.onboarded.map(|v| v == 1),
        theme: row.theme,
        currency: row.currency,
        timezone: row.timezone,
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The reader must use the name the issuer writes. The Rust worker used to
    /// issue `sampada_session` but read a cookie called `session`, so every
    /// signed-in user got a 401 from /api/v1/auth/me.
    #[test]
    fn the_session_cookie_is_read_under_the_name_it_is_issued() {
        assert_eq!(
            session_token_from(Some("foo=bar; sampada_session=tok123")),
            Some("tok123".to_string())
        );
        assert_eq!(
            crate::crypto::SESSION_COOKIE_NAME,
            "sampada_session",
            "the issuer and the reader must agree"
        );
    }

    #[test]
    fn a_missing_session_cookie_is_none() {
        assert_eq!(session_token_from(Some("foo=bar")), None);
        assert_eq!(session_token_from(None), None);
    }

    /// `users.onboarded` is NULL until the user completes onboarding, and it
    /// is NULL for every user in production today. Decoding it as a plain
    /// `i64` failed on the NULL, so GET /api/v1/auth/me was a 500 for every
    /// signed-in user. The TypeScript worker mapped null to null, not false.
    #[test]
    fn a_null_onboarded_flag_stays_null() {
        let row = |onboarded| SessionUserRow {
            id: "u1".to_string(),
            email: "a@b.com".to_string(),
            first_name: None,
            last_name: None,
            avatar_url: None,
            onboarded,
            theme: None,
            currency: None,
            timezone: None,
            expires_at: "2027-01-01T00:00:00+00:00".to_string(),
            revoked_at: None,
        };

        assert_eq!(auth_user_from_row(row(None)).onboarded, None);
        assert_eq!(auth_user_from_row(row(Some(0))).onboarded, Some(false));
        assert_eq!(auth_user_from_row(row(Some(1))).onboarded, Some(true));
    }
}
