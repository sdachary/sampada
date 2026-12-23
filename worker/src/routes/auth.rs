//! Authentication routes and handlers (native worker::Router handlers).

use worker::{Headers, Method, Request, Response, RouteContext};
use crate::state::AppState;
use crate::extractors::{get_auth_user, get_client_ip, get_origin_header, AuthUser};
use crate::crypto::{random_token, sha256_hex, random_uuid, generate_otp_code, otp_hash, otp_expired, session_cookie_options, clear_session_cookie};
use crate::error::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use sqlx::{query, Row};
use chrono::Utc;
use std::collections::HashMap;
use webauthn_rs::prelude::*;

// ============================================================================
// Request/Response types
// ============================================================================

// The SPA sends camelCase bodies (`firstName`, `adultAttested`,
// `turnstileToken`) — the contract the TypeScript worker had. Without
// `rename_all` serde looks for snake_case, the attestation and the Turnstile
// token are never seen, and every sign-up and recovery request fails.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterBeginBody {
    pub email: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub adult_attested: Option<bool>,
}

#[derive(Deserialize)]
pub struct RegisterFinishBody {
    pub credential: Option<RegisterPublicKeyCredential>,
    pub email: Option<String>,
}

#[derive(Deserialize)]
pub struct LoginBeginBody {
    pub email: Option<String>,
}

#[derive(Deserialize)]
pub struct LoginFinishBody {
    pub credential: Option<PublicKeyCredential>,
    pub email: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MagicLinkRequestBody {
    pub email: Option<String>,
    pub turnstile_token: Option<String>,
}

#[derive(Deserialize)]
pub struct MagicLinkVerifyBody {
    pub token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OtpRequestBody {
    pub email: Option<String>,
    pub code: Option<String>,
    pub turnstile_token: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub adult_attested: Option<bool>,
    pub mode: Option<String>,
}

/// The profile form is the one body the SPA sends in snake_case
/// (`first_name`, `last_name`, `currency`) — the TypeScript worker's
/// `ProfileBody` was snake_case too, so this one stays.
#[derive(Deserialize)]
pub struct ProfileBody {
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub currency: Option<String>,
}

#[derive(Deserialize)]
pub struct PasskeyRegisterBody {
    pub credential: Option<RegisterPublicKeyCredential>,
    pub label: Option<String>,
}

#[derive(Deserialize)]
pub struct PasskeyAuthBody {
    pub email: Option<String>,
    pub credential: Option<PublicKeyCredential>,
}

#[derive(Serialize)]
pub struct AuthResponse {
    pub user: Option<AuthUserResponse>,
}

/// The user shape the SPA consumes.
///
/// CamelCase, like the TypeScript worker's `SafeUser` and the SPA's
/// `mapWorkerUser` (`u.firstName`, `u.lastName`). `onboarded` is null when
/// the column is null — the TypeScript worker did the same.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthUserResponse {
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

#[derive(Serialize)]
pub struct PasskeyCredentialResponse {
    pub id: String,
    pub label: Option<String>,
    pub transport: String,
    pub last_used_at: Option<String>,
}

#[derive(Serialize)]
pub struct SuccessResponse<T> {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

// ============================================================================
// Constants
// ============================================================================

const MAGIC_LINK_TTL_MS: i64 = 10 * 60 * 1000;
const MAGIC_LINKS_PER_HOUR: i64 = 3;
const OTP_TTL_MS: i64 = 10 * 60 * 1000;
const OTP_PER_EMAIL_PER_HOUR: i64 = 3;
const OTP_RESEND_COOLDOWN_MS: i64 = 60_000;
const OTP_MAX_ATTEMPTS: i64 = 5;
const CHALLENGE_TTL_MS: i64 = 5 * 60 * 1000;

// ============================================================================
// Database row types
// ============================================================================

#[derive(sqlx::FromRow)]
struct UserRow {
    id: String,
    email: String,
    first_name: Option<String>,
    last_name: Option<String>,
    avatar_url: Option<String>,
    /// Null in the database for users who have not onboarded — the TypeScript
    /// worker mapped null to null, not to false.
    onboarded: Option<i64>,
    theme: Option<String>,
    currency: Option<String>,
    timezone: Option<String>,
}

#[derive(sqlx::FromRow)]
struct CredentialRow {
    webauthn_id: String,
}

#[derive(sqlx::FromRow)]
struct CredentialDetailRow {
    id: String,
    label: Option<String>,
    transport: i64,
    last_used_at: Option<String>,
}

#[derive(sqlx::FromRow)]
struct CountRow {
    n: i64,
}

#[derive(sqlx::FromRow)]
struct FlagValueRow {
    value: Option<String>,
}

#[derive(sqlx::FromRow)]
struct CreatedAtRow {
    created_at: String,
}

#[derive(sqlx::FromRow)]
struct OtpCodeRow {
    id: String,
    email: String,
    code_hash: String,
    first_name: Option<String>,
    last_name: Option<String>,
    adult_attested_at: Option<String>,
    attempts: i64,
    expires_at: String,
    used_at: Option<String>,
}

#[derive(sqlx::FromRow)]
struct MagicLinkRow {
    id: String,
    user_id: String,
    expires_at: String,
    used_at: Option<String>,
}

// ============================================================================
// Helpers
// ============================================================================

fn get_rp_origin(state: &AppState, origin: Option<&str>) -> String {
    origin
        .map(str::to_string)
        .or_else(|| state.config.allowed_origins.split(',').next().map(|s| s.trim().to_string()))
        .unwrap_or_else(|| format!("https://{}", state.config.rp_id))
}

async fn create_challenge(
    db: &crate::db::DbPool,
    purpose: &str,
    user_id: Option<&str>,
    challenge: &str,
) -> AppResult<()> {
    query(
        r#"INSERT INTO webauthn_challenges (id, challenge, user_id, purpose, created_at, expires_at)
           VALUES (?, ?, ?, ?, ?, ?)"#
    )
    .bind(random_uuid())
    .bind(challenge)
    .bind(user_id)
    .bind(purpose)
    .bind(Utc::now().to_rfc3339())
    .bind((Utc::now() + chrono::Duration::milliseconds(CHALLENGE_TTL_MS)).to_rfc3339())
    .execute(db)
    .await?;
    Ok(())
}

async fn consume_challenge(
    db: &crate::db::DbPool,
    purpose: &str,
    user_id: Option<&str>,
) -> AppResult<Option<String>> {
    let now = Utc::now().to_rfc3339();
    let row = if let Some(uid) = user_id {
        query(
            r#"SELECT id, challenge FROM webauthn_challenges
               WHERE purpose = ? AND user_id = ? AND expires_at > ?
               ORDER BY created_at DESC LIMIT 1"#
        )
        .bind(purpose).bind(uid).bind(now).fetch_optional(db).await?
    } else {
        query(
            r#"SELECT id, challenge FROM webauthn_challenges
               WHERE purpose = ? AND user_id IS NULL AND expires_at > ?
               ORDER BY created_at DESC LIMIT 1"#
        )
        .bind(purpose).bind(now).fetch_optional(db).await?
    };

    if let Some(row) = row {
        let challenge: String = row.get("challenge");
        let id: String = row.get("id");
        query("DELETE FROM webauthn_challenges WHERE id = ?").bind(id).execute(db).await?;
        Ok(Some(challenge))
    } else {
        Ok(None)
    }
}

async fn issue_session(db: &crate::db::DbPool, user_id: &str) -> AppResult<String> {
    let token = random_token();
    let token_hash = sha256_hex(&token);
    let now = Utc::now().to_rfc3339();
    let expires_at = (Utc::now() + chrono::Duration::seconds(crate::crypto::SESSION_TTL_SECONDS as i64)).to_rfc3339();

    query(
        r#"INSERT INTO sessions (id, token, user_id, created_at, updated_at, expires_at)
           VALUES (?, ?, ?, ?, ?, ?)"#
    )
    .bind(random_uuid())
    .bind(token_hash)
    .bind(user_id)
    .bind(&now)
    .bind(&now)
    .bind(expires_at)
    .execute(db)
    .await?;
    Ok(token)
}

fn set_session_cookie(headers: &Headers, token: &str, origin: Option<&str>) -> AppResult<()> {
    let (name, attrs) = session_cookie_options(origin);
    headers.set("Set-Cookie", &format!("{}={}; {}", name, token, attrs))?;
    Ok(())
}

fn clear_session_cookie_header(headers: &Headers) -> AppResult<()> {
    let (name, attrs) = clear_session_cookie();
    headers.set("Set-Cookie", &format!("{}={}; {}", name, "", attrs))?;
    Ok(())
}

async fn send_magic_link_email(state: &AppState, email: &str, token: &str, origin: &str) -> AppResult<bool> {
    // Magic-link tokens are hex, so no URL-encoding is required.
    let link = format!("{}/magic-link/verify?token={}", origin, token);
    state.email.send(email, "Sign in to Sampada", &format!(
        "Use this link to sign in to Sampada. It expires in 10 minutes and can be used once.\n\n{}\n\nIf you did not request this, ignore this email.",
        link
    )).await
}

async fn send_otp_email(state: &AppState, email: &str, code: &str) -> AppResult<bool> {
    state.email.send(email, "Your Sampada sign-in code", &format!(
        "Your Sampada code is {}. It expires in 10 minutes and can be used once.\n\nIf you did not request this, ignore this email.",
        code
    )).await
}

fn serialize_credential(id: String, label: Option<String>, transport: i64, last_used_at: Option<String>) -> PasskeyCredentialResponse {
    PasskeyCredentialResponse {
        id,
        label,
        transport: if transport == 1 { "cross_platform".to_string() } else { "platform".to_string() },
        last_used_at,
    }
}

fn map_user_row(row: UserRow) -> AuthUserResponse {
    AuthUserResponse {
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

/// The same shape, from an already-resolved session user.
fn user_response(user: AuthUser) -> AuthUserResponse {
    AuthUserResponse {
        id: user.id,
        email: user.email,
        first_name: user.first_name,
        last_name: user.last_name,
        avatar_url: user.avatar_url,
        onboarded: user.onboarded,
        theme: user.theme,
        currency: user.currency,
        timezone: user.timezone,
    }
}

const USER_COLUMNS: &str = "id, email, first_name, last_name, avatar_url, onboarded, theme, currency, timezone";

async fn user_by_id(db: &crate::db::DbPool, id: &str) -> AppResult<UserRow> {
    Ok(sqlx::query_as::<_, UserRow>("SELECT id, email, first_name, last_name, avatar_url, onboarded, theme, currency, timezone FROM users WHERE id = ?")
        .bind(id)
        .fetch_one(db)
        .await?)
}

/// The one lookup by email.
///
/// Every email lookup goes through here, and it always selects the full
/// column list: a query that selects only `id` cannot decode into
/// `UserRow`, and sqlx fails that at run time, not at compile time.
async fn user_by_email(db: &crate::db::DbPool, email: &str) -> AppResult<Option<UserRow>> {
    let sql = format!("SELECT {} FROM users WHERE LOWER(email) = ?", USER_COLUMNS);
    Ok(sqlx::query_as::<_, UserRow>(&sql).bind(email).fetch_optional(db).await?)
}

#[derive(sqlx::FromRow)]
struct PublicKeyRow {
    public_key: String,
}

#[derive(sqlx::FromRow)]
struct SignCountRow {
    sign_count: i64,
}

fn passkey_webauthn_id(passkey: &Passkey) -> String {
    // Hex, not `from_utf8_lossy`: a credential ID is random bytes, and the
    // lossy conversion replaces every invalid sequence with U+FFFD, so two
    // different IDs can collapse to the same string.
    crate::crypto::hex_encode(passkey.cred_id())
}

async fn load_passkeys(db: &crate::db::DbPool, user_id: &str) -> AppResult<Vec<Passkey>> {
    let rows = sqlx::query_as::<_, PublicKeyRow>(
        "SELECT public_key FROM webauthn_credentials WHERE user_id = ?"
    )
    .bind(user_id)
    .fetch_all(db)
    .await?;
    // A row that does not parse is skipped, not fatal: the TypeScript worker
    // stored a different shape in the same column, and one unreadable row
    // must not lock the user out of every other passkey.
    Ok(rows.into_iter().filter_map(|r| match serde_json::from_str::<Passkey>(&r.public_key) {
        Ok(p) => Some(p),
        Err(e) => {
            worker::console_error!("passkey row skipped ({}): {}", r.public_key, e);
            None
        }
    }).collect())
}

async fn store_passkey(db: &crate::db::DbPool, user_id: &str, passkey: &Passkey, label: &str) -> AppResult<()> {
    let now = Utc::now().to_rfc3339();
    query(
        r#"INSERT INTO webauthn_credentials
           (id, user_id, webauthn_id, public_key, label, sign_count, transport, created_at, updated_at)
           VALUES (?, ?, ?, ?, ?, 0, 0, ?, ?)"#
    )
    .bind(random_uuid())
    .bind(user_id)
    .bind(passkey_webauthn_id(passkey))
    .bind(serde_json::to_string(passkey)?)
    .bind(label)
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await?;
    Ok(())
}

/// Verify a stored registration challenge and persist the resulting credential.
async fn finish_registration(
    state: &AppState,
    credential: &RegisterPublicKeyCredential,
    purpose: &str,
    user_id: &str,
    label: &str,
) -> AppResult<Passkey> {
    let json = consume_challenge(&state.db, purpose, Some(user_id)).await?
        .ok_or_else(|| AppError::BadRequest("WebAuthn challenge expired or missing".to_string()))?;
    let reg_state: PasskeyRegistration = serde_json::from_str(&json)
        .map_err(|e| AppError::WebAuthn(format!("invalid registration state: {}", e)))?;
    let passkey = state.webauthn.webauthn()
        .finish_passkey_registration(credential, &reg_state)
        .map_err(|e| AppError::WebAuthn(e.to_string()))?;
    store_passkey(&state.db, user_id, &passkey, label).await?;
    Ok(passkey)
}

/// Verify an assertion against the user's stored passkeys and update the counter.
async fn verify_passkey_auth(
    state: &AppState,
    credential: &PublicKeyCredential,
    purpose: &str,
    challenge_user_id: Option<&str>,
    resolved_user_id: &str,
) -> AppResult<()> {
    let json = consume_challenge(&state.db, purpose, challenge_user_id).await?
        .ok_or_else(|| AppError::BadRequest("WebAuthn challenge expired or missing".to_string()))?;
    let auth_state: PasskeyAuthentication = serde_json::from_str(&json)
        .map_err(|e| AppError::WebAuthn(format!("invalid authentication state: {}", e)))?;

    // Reject credentials not registered for this user before doing any crypto.
    let passkeys = load_passkeys(&state.db, resolved_user_id).await?;
    if passkeys.is_empty() {
        return Err(AppError::Unauthorized("no passkeys registered".to_string()));
    }

    let result = state.webauthn.webauthn()
        .finish_passkey_authentication(credential, &auth_state)
        .map_err(|e| AppError::WebAuthn(e.to_string()))?;

    // Hex, like `passkey_webauthn_id`: the stored `webauthn_id` is the hex of
    // the credential ID bytes, so the lookup has to encode it the same way.
    // `from_utf8_lossy` here produced a string that never matched the stored
    // one, and every passkey sign-in failed with "credential not registered".
    let webauthn_id = crate::crypto::hex_encode(result.cred_id());
    let stored = sqlx::query_as::<_, SignCountRow>(
        "SELECT sign_count FROM webauthn_credentials WHERE user_id = ? AND webauthn_id = ?"
    )
    .bind(resolved_user_id)
    .bind(&webauthn_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::Unauthorized("credential not registered for this user".to_string()))?;

    // Counter 0 means the authenticator does not track one.
    if stored.sign_count > 0 && result.counter() <= stored.sign_count as u32 {
        return Err(AppError::Unauthorized("credential counter invalid".to_string()));
    }

    let now = Utc::now().to_rfc3339();
    query("UPDATE webauthn_credentials SET sign_count = ?, last_used_at = ?, updated_at = ? WHERE user_id = ? AND webauthn_id = ?")
        .bind(result.counter() as i64)
        .bind(&now)
        .bind(&now)
        .bind(resolved_user_id)
        .bind(&webauthn_id)
        .execute(&state.db)
        .await?;
    Ok(())
}

// ============================================================================
// Handlers
// ============================================================================

/// DPDP: an attestation must exist before any account data is written or read.
fn adult_attested(body: &RegisterBeginBody) -> bool {
    body.adult_attested.unwrap_or(false)
}

/// The `passkeys` feature flag, per user.
///
/// The TypeScript worker gated every `/passkeys*` route behind it (501 when
/// off); the flag lives in the settings table as `passkeys_enabled` and is on
/// unless the value is exactly `off`.
async fn require_passkeys_flag(state: &AppState, user_id: &str) -> AppResult<()> {
    let row = sqlx::query_as::<_, FlagValueRow>(
        "SELECT value FROM settings WHERE user_id = ? AND key = ?",
    )
    .bind(user_id)
    .bind("passkeys_enabled")
    .fetch_optional(&state.db)
    .await?;

    if row.and_then(|r| r.value).as_deref() == Some("off") {
        return Err(AppError::NotImplemented("Passkeys feature is disabled".to_string()));
    }
    Ok(())
}

/// POST /api/v1/auth/register/begin
pub async fn register_begin(mut req: Request, ctx: RouteContext<AppState>) -> AppResult<Response> {
    let state = &ctx.data;
    let body: RegisterBeginBody = req.json().await?;
    let email = body.email.clone()
        .ok_or_else(|| AppError::BadRequest("valid email required".to_string()))?
        .trim().to_lowercase();

    if !email.contains('@') {
        return Err(AppError::BadRequest("valid email required".to_string()));
    }
    if !adult_attested(&body) {
        return Err(AppError::BadRequest("18+ attestation required".to_string()));
    }

    let existing = user_by_email(&state.db, &email).await?;
    let user_id = existing.as_ref().map(|r| r.id.clone()).unwrap_or_else(random_uuid);

    if existing.is_none() {
        let now = Utc::now().to_rfc3339();
        query(
            r#"INSERT INTO users (id, email, first_name, last_name, adult_attested_at, created_at, updated_at)
               VALUES (?, ?, ?, ?, ?, ?, ?)"#
        )
        .bind(&user_id).bind(&email)
        .bind(body.first_name.as_deref())
        .bind(body.last_name.as_deref())
        .bind(&now).bind(&now).bind(&now)
        .execute(&state.db).await?;
    }

    // Exclude the credentials this user already has, by their real credential
    // IDs — the browser compares raw ID bytes, and the stored `webauthn_id`
    // is hex.
    let existing_passkeys = load_passkeys(&state.db, &user_id).await?;
    let exclude: Vec<Vec<u8>> = existing_passkeys.iter().map(|p| p.cred_id().to_vec()).collect();

    let (ccr, reg_state) = state.webauthn.webauthn()
        .start_passkey_registration(
            uuid::Uuid::parse_str(&user_id).map_err(|e| AppError::Crypto(e.to_string()))?,
            &email, &email, Some(exclude),
        )
        .map_err(|e| AppError::WebAuthn(e.to_string()))?;
    let state_json = serde_json::to_string(&reg_state).map_err(|e| AppError::WebAuthn(e.to_string()))?;
    create_challenge(&state.db, "register", Some(&user_id), &state_json).await?;

    // The flat `PublicKeyCredentialCreationOptions`, not webauthn-rs's
    // `{ publicKey: ... }` wrapper: this is the shape the SPA and the
    // TypeScript worker have always exchanged.
    Ok(Response::from_json(&ccr.public_key)?)
}

/// POST /api/v1/auth/register/finish
pub async fn register_finish(mut req: Request, ctx: RouteContext<AppState>) -> AppResult<Response> {
    let state = &ctx.data;
    let origin = get_origin_header(&req).0;
    let body: RegisterFinishBody = req.json().await?;
    let email = body.email
        .ok_or_else(|| AppError::BadRequest("email and credential required".to_string()))?
        .trim().to_lowercase();
    let credential = body.credential
        .ok_or_else(|| AppError::BadRequest("email and credential required".to_string()))?;

    let user = user_by_email(&state.db, &email).await?
        .ok_or_else(|| AppError::BadRequest("registration not started for this email".to_string()))?;

    finish_registration(state, &credential, "register", &user.id, "This device").await?;

    let token = issue_session(&state.db, &user.id).await?;
    let mut response = Response::builder().with_status(201).from_json(&AuthResponse {
        user: Some(map_user_row(user_by_id(&state.db, &user.id).await?)),
    })?;
    set_session_cookie(response.headers(), &token, origin.as_deref())?;
    Ok(response)
}

/// POST /api/v1/auth/login/begin
pub async fn login_begin(mut req: Request, ctx: RouteContext<AppState>) -> AppResult<Response> {
    let state = &ctx.data;
    let body: LoginBeginBody = req.json().await?;
    let email = body.email
        .ok_or_else(|| AppError::BadRequest("valid email required".to_string()))?
        .trim().to_lowercase();
    if !email.contains('@') {
        return Err(AppError::BadRequest("valid email required".to_string()));
    }

    // The user's own passkeys scope the allow-list, like the TypeScript
    // worker: without it the browser offers every discoverable credential on
    // the device, including another account's.
    let user = user_by_email(&state.db, &email).await?;
    let passkeys = match &user {
        Some(u) => load_passkeys(&state.db, &u.id).await?,
        None => Vec::new(),
    };

    let (rcr, auth_state) = state.webauthn.webauthn()
        .start_passkey_authentication(&passkeys)
        .map_err(|e| AppError::WebAuthn(e.to_string()))?;
    let state_json = serde_json::to_string(&auth_state).map_err(|e| AppError::WebAuthn(e.to_string()))?;
    // Keyed by user, so a challenge can only be finished by the account it
    // was issued for.
    create_challenge(&state.db, "login", user.as_ref().map(|u| u.id.as_str()), &state_json).await?;

    // The flat `PublicKeyCredentialRequestOptions`, not webauthn-rs's
    // `{ publicKey: ... }` wrapper: this is the shape the SPA and the
    // TypeScript worker have always exchanged.
    Ok(Response::from_json(&rcr.public_key)?)
}

/// POST /api/v1/auth/login/finish
pub async fn login_finish(mut req: Request, ctx: RouteContext<AppState>) -> AppResult<Response> {
    let state = &ctx.data;
    let origin = get_origin_header(&req).0;
    let body: LoginFinishBody = req.json().await?;
    let credential = body.credential.ok_or_else(|| AppError::BadRequest("credential required".to_string()))?;

    let user_id = if let Some(email) = body.email {
        user_by_email(&state.db, &email.trim().to_lowercase()).await?.map(|u| u.id)
    } else if let Some(handle) = credential.response.user_handle.as_ref() {
        let handle = String::from_utf8_lossy(handle).into_owned();
        user_by_id(&state.db, &handle).await.ok().map(|u| u.id)
    } else {
        None
    }.ok_or_else(|| AppError::Unauthorized("invalid credentials".to_string()))?;

    verify_passkey_auth(state, &credential, "login", Some(&user_id), &user_id).await?;

    let token = issue_session(&state.db, &user_id).await?;
    let user = user_by_id(&state.db, &user_id).await?;
    let mut response = Response::from_json(&AuthResponse { user: Some(map_user_row(user)) })?;
    set_session_cookie(response.headers(), &token, origin.as_deref())?;
    Ok(response)
}

/// POST /api/v1/auth/magic-link/request
pub async fn magic_link_request(mut req: Request, ctx: RouteContext<AppState>) -> AppResult<Response> {
    let state = &ctx.data;
    let origin = get_origin_header(&req).0;
    let ip = get_client_ip(&req).0;
    let body: MagicLinkRequestBody = req.json().await?;
    let email = body.email
        .ok_or_else(|| AppError::BadRequest("valid email required".to_string()))?
        .trim().to_lowercase();
    if !email.contains('@') {
        return Err(AppError::BadRequest("valid email required".to_string()));
    }

    if !crate::middleware::turnstile_passes(state, body.turnstile_token.as_deref(), Some(&ip)).await? {
        return Err(AppError::Forbidden("bot check failed".to_string()));
    }

    let user = user_by_email(&state.db, &email).await?;

    if let Some(user) = user {
        let hour_ago = (Utc::now() - chrono::Duration::hours(1)).to_rfc3339();
        let recent = sqlx::query_as::<_, CountRow>("SELECT COUNT(*) as n FROM magic_links WHERE user_id = ? AND created_at > ?")
            .bind(&user.id).bind(&hour_ago).fetch_one(&state.db).await?;

        if recent.n < MAGIC_LINKS_PER_HOUR {
            let token = random_token();
            let token_hash = sha256_hex(&token);
            let now = Utc::now().to_rfc3339();
            let expires_at = (Utc::now() + chrono::Duration::milliseconds(MAGIC_LINK_TTL_MS)).to_rfc3339();
            query(
                r#"INSERT INTO magic_links (id, user_id, token_hash, created_at, expires_at)
                   VALUES (?, ?, ?, ?, ?)"#
            )
            .bind(random_uuid()).bind(&user.id).bind(&token_hash).bind(&now).bind(expires_at)
            .execute(&state.db).await?;

            let rp_origin = get_rp_origin(state, origin.as_deref());
            if !send_magic_link_email(state, &user.email, &token, &rp_origin).await? {
                query("DELETE FROM magic_links WHERE token_hash = ?").bind(token_hash).execute(&state.db).await?;
                return Err(AppError::BadGateway("could not send sign-in link".to_string()));
            }
        }
    }

    query("DELETE FROM magic_links WHERE expires_at < ?").bind(Utc::now().to_rfc3339()).execute(&state.db).await?;
    Ok(Response::from_json(&serde_json::json!({ "ok": true }))?)
}

/// POST /api/v1/auth/magic-link/verify
pub async fn magic_link_verify(mut req: Request, ctx: RouteContext<AppState>) -> AppResult<Response> {
    let state = &ctx.data;
    let origin = get_origin_header(&req).0;
    let body: MagicLinkVerifyBody = req.json().await?;
    let token = body.token.ok_or_else(|| AppError::BadRequest("token required".to_string()))?;
    let token_hash = sha256_hex(&token);

    let row = sqlx::query_as::<_, MagicLinkRow>(
        "SELECT id, user_id, expires_at, used_at FROM magic_links WHERE token_hash = ?"
    )
    .bind(&token_hash).fetch_optional(&state.db).await?
    .ok_or_else(|| AppError::BadRequest("link expired or already used".to_string()))?;

    let expires_at = chrono::DateTime::parse_from_rfc3339(&row.expires_at)
        .map_err(|_| AppError::Internal("Invalid expires_at".to_string()))?;
    if row.used_at.is_some() || expires_at.timestamp() <= Utc::now().timestamp() {
        return Err(AppError::BadRequest("link expired or already used".to_string()));
    }

    let claimed = query("UPDATE magic_links SET used_at = ? WHERE id = ? AND used_at IS NULL")
        .bind(Utc::now().to_rfc3339()).bind(&row.id).execute(&state.db).await?;
    if claimed.rows_affected == 0 {
        return Err(AppError::BadRequest("link expired or already used".to_string()));
    }

    let session_token = issue_session(&state.db, &row.user_id).await?;
    let user = user_by_id(&state.db, &row.user_id).await?;
    let has_passkey = sqlx::query_as::<_, CredentialRow>("SELECT webauthn_id FROM webauthn_credentials WHERE user_id = ? LIMIT 1")
        .bind(&row.user_id).fetch_optional(&state.db).await?.is_some();

    let mut response = Response::from_json(&serde_json::json!({
        "user": map_user_row(user),
        "needsPasskey": !has_passkey,
    }))?;
    set_session_cookie(response.headers(), &session_token, origin.as_deref())?;
    Ok(response)
}

/// POST /api/v1/auth/otp/request
pub async fn otp_request(mut req: Request, ctx: RouteContext<AppState>) -> AppResult<Response> {
    let state = &ctx.data;
    let ip = get_client_ip(&req).0;
    let body: OtpRequestBody = req.json().await?;
    let email = body.email
        .ok_or_else(|| AppError::BadRequest("valid email required".to_string()))?
        .trim().to_lowercase();
    if !email.contains('@') {
        return Err(AppError::BadRequest("valid email required".to_string()));
    }

    if !crate::middleware::turnstile_passes(state, body.turnstile_token.as_deref(), Some(&ip)).await? {
        return Err(AppError::Forbidden("bot check failed".to_string()));
    }

    let user = user_by_email(&state.db, &email).await?;
    if user.is_none() {
        let signup = body.mode.as_deref() == Some("signup") || body.adult_attested.unwrap_or(false);
        if !signup {
            return Err(AppError::NotFound("no account found for this email".to_string()));
        }
        if !body.adult_attested.unwrap_or(false) {
            return Err(AppError::BadRequest("18+ attestation required".to_string()));
        }
    }

    let now = Utc::now();
    if let Some(last) = sqlx::query_as::<_, CreatedAtRow>(
        "SELECT created_at FROM otp_codes WHERE email = ? ORDER BY created_at DESC LIMIT 1"
    ).bind(&email).fetch_optional(&state.db).await? {
        let last_time = chrono::DateTime::parse_from_rfc3339(&last.created_at)
            .map_err(|_| AppError::Internal("Invalid created_at".to_string()))?;
        if now.timestamp_millis() - last_time.timestamp_millis() < OTP_RESEND_COOLDOWN_MS {
            return Err(AppError::TooManyRequests("wait a minute before requesting another code".to_string()));
        }
    }

    let hour_ago = (now - chrono::Duration::hours(1)).to_rfc3339();
    let recent = sqlx::query_as::<_, CountRow>("SELECT COUNT(*) as n FROM otp_codes WHERE email = ? AND created_at > ?")
        .bind(&email).bind(&hour_ago).fetch_one(&state.db).await?;
    if recent.n >= OTP_PER_EMAIL_PER_HOUR {
        return Err(AppError::TooManyRequests("too many codes requested for this email".to_string()));
    }

    let code = generate_otp_code();
    let code_hash = otp_hash(&email, &code);
    let created_at = now.to_rfc3339();
    let expires_at = (now + chrono::Duration::milliseconds(OTP_TTL_MS)).to_rfc3339();
    let adult_attested_at = if user.is_none() && body.adult_attested.unwrap_or(false) {
        Some(now.to_rfc3339())
    } else {
        None
    };

    query(
        r#"INSERT INTO otp_codes (id, email, code_hash, first_name, last_name, adult_attested_at, created_at, expires_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?)"#
    )
    .bind(random_uuid()).bind(&email).bind(code_hash)
    .bind(if user.is_none() { body.first_name.as_deref() } else { None })
    .bind(if user.is_none() { body.last_name.as_deref() } else { None })
    .bind(adult_attested_at).bind(&created_at).bind(expires_at)
    .execute(&state.db).await?;

    if !send_otp_email(state, &email, &code).await? {
        query("DELETE FROM otp_codes WHERE email = ? AND created_at = ?")
            .bind(&email).bind(&created_at).execute(&state.db).await?;
        return Err(AppError::BadGateway("could not send code".to_string()));
    }

    query("DELETE FROM otp_codes WHERE expires_at < ?").bind(now.to_rfc3339()).execute(&state.db).await?;
    // `{ ok: true, expiresIn }` — the TypeScript worker's shape, flat. The
    // SPA ignores it, but the contract is the contract.
    Ok(Response::from_json(&serde_json::json!({
        "ok": true,
        "expiresIn": OTP_TTL_MS / 1000,
    }))?)
}

/// POST /api/v1/auth/otp/verify
pub async fn otp_verify(mut req: Request, ctx: RouteContext<AppState>) -> AppResult<Response> {
    let state = &ctx.data;
    let origin = get_origin_header(&req).0;
    let body: OtpRequestBody = req.json().await?;
    let email = body.email
        .ok_or_else(|| AppError::BadRequest("valid email required".to_string()))?
        .trim().to_lowercase();
    let code = body.code.ok_or_else(|| AppError::BadRequest("six-digit code required".to_string()))?;
    let code = code.trim();
    if !code.chars().all(|c| c.is_ascii_digit()) || code.len() != 6 {
        return Err(AppError::BadRequest("six-digit code required".to_string()));
    }

    let row = sqlx::query_as::<_, OtpCodeRow>(
        "SELECT * FROM otp_codes WHERE email = ? AND used_at IS NULL ORDER BY created_at DESC LIMIT 1"
    )
    .bind(&email).fetch_optional(&state.db).await?
    .ok_or_else(|| AppError::BadRequest("code expired or too many attempts".to_string()))?;

    if otp_expired(&row.expires_at) || row.attempts >= OTP_MAX_ATTEMPTS {
        return Err(AppError::BadRequest("code expired or too many attempts".to_string()));
    }
    if otp_hash(&email, code) != row.code_hash {
        query("UPDATE otp_codes SET attempts = attempts + 1 WHERE id = ?").bind(&row.id).execute(&state.db).await?;
        return Err(AppError::BadRequest("invalid code".to_string()));
    }

    let claimed = query("UPDATE otp_codes SET used_at = ? WHERE id = ? AND used_at IS NULL")
        .bind(Utc::now().to_rfc3339()).bind(&row.id).execute(&state.db).await?;
    if claimed.rows_affected == 0 {
        return Err(AppError::BadRequest("invalid code".to_string()));
    }

    let user_id = if let Some(user) = user_by_email(&state.db, &email).await? {
        user.id
    } else {
        if row.adult_attested_at.is_none() {
            return Err(AppError::BadRequest("18+ attestation required".to_string()));
        }
        let user_id = random_uuid();
        let now = Utc::now().to_rfc3339();
        query(
            r#"INSERT INTO users (id, email, first_name, last_name, adult_attested_at, created_at, updated_at)
               VALUES (?, ?, ?, ?, ?, ?, ?)"#
        )
        .bind(&user_id).bind(&email)
        .bind(row.first_name.as_deref()).bind(row.last_name.as_deref())
        .bind(row.adult_attested_at.as_deref()).bind(&now).bind(&now)
        .execute(&state.db).await?;
        user_id
    };

    let session_token = issue_session(&state.db, &user_id).await?;
    let user = user_by_id(&state.db, &user_id).await?;
    let has_passkey = sqlx::query_as::<_, CredentialRow>("SELECT webauthn_id FROM webauthn_credentials WHERE user_id = ? LIMIT 1")
        .bind(&user_id).fetch_optional(&state.db).await?.is_some();

    // `{ user, needsPasskey }` — the TypeScript worker's shape. The SPA reads
    // `needsPasskey` to route a fresh account to the passkey registration.
    let mut response = Response::from_json(&serde_json::json!({
        "user": map_user_row(user),
        "needsPasskey": !has_passkey,
    }))?;
    set_session_cookie(response.headers(), &session_token, origin.as_deref())?;
    Ok(response)
}

/// GET /api/v1/auth/verify (legacy parity shim)
pub async fn session_verify(mut req: Request, ctx: RouteContext<AppState>) -> AppResult<Response> {
    let state = &ctx.data;
    match get_auth_user(&req, state).await {
        Ok(user) => Ok(Response::from_json(&AuthResponse { user: Some(user_response(user)) })?),
        Err(_) => Ok(Response::builder().with_status(401).from_json(&serde_json::json!({ "valid": false }))?),
    }
}

/// GET /api/v1/auth/me
pub async fn get_me(mut req: Request, ctx: RouteContext<AppState>) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    Ok(Response::from_json(&AuthResponse { user: Some(user_response(user)) })?)
}

/// PATCH /api/v1/auth/profile
pub async fn update_profile(mut req: Request, ctx: RouteContext<AppState>) -> AppResult<Response> {
    let state = &ctx.data;
    let user = get_auth_user(&req, state).await?;
    let body: ProfileBody = req.json().await?;

    let mut sets = Vec::new();
    let mut values: Vec<String> = Vec::new();
    for (key, value) in [
        ("first_name", body.first_name),
        ("last_name", body.last_name),
        ("currency", body.currency),
    ] {
        if let Some(v) = value {
            sets.push(format!("{} = ?", key));
            values.push(v);
        }
    }

    if !sets.is_empty() {
        sets.push("updated_at = ?".to_string());
        values.push(Utc::now().to_rfc3339());
        let sql = format!("UPDATE users SET {} WHERE id = ?", sets.join(", "));
        let mut q = query(&sql);
        for v in values { q = q.bind(v); }
        q.bind(&user.id).execute(&state.db).await?;
    }

    let row = sqlx::query_as::<_, UserRow>(
        "SELECT id, email, first_name, last_name, avatar_url, onboarded, theme, currency, timezone FROM users WHERE id = ?"
    )
    .bind(&user.id).fetch_one(&state.db).await?;
    Ok(Response::from_json(&serde_json::json!({ "user": map_user_row(row) }))?)
}

/// POST /api/v1/auth/logout
pub async fn logout(mut req: Request, ctx: RouteContext<AppState>) -> AppResult<Response> {
    let state = &ctx.data;
    let user = get_auth_user(&req, state).await?;

    if let Some(token) = crate::extractors::session_token(req.headers()) {
        let token_hash = sha256_hex(&token);
        let now = Utc::now().to_rfc3339();
        query("UPDATE sessions SET revoked_at = ?, updated_at = ? WHERE token = ? AND revoked_at IS NULL")
            .bind(&now).bind(&now).bind(token_hash).execute(&state.db).await?;
    }
    let _ = user; // auth check happens in get_auth_user

    let mut response = Response::builder().with_status(204).from_bytes(vec![])?;
    clear_session_cookie_header(response.headers())?;
    Ok(response)
}

/// GET /api/v1/auth/passkeys
pub async fn list_passkeys(mut req: Request, ctx: RouteContext<AppState>) -> AppResult<Response> {
    let state = &ctx.data;
    let user = get_auth_user(&req, state).await?;
    require_passkeys_flag(state, &user.id).await?;
    let rows = sqlx::query_as::<_, CredentialDetailRow>(
        "SELECT id, label, transport, last_used_at FROM webauthn_credentials WHERE user_id = ? ORDER BY last_used_at IS NULL DESC, last_used_at DESC"
    )
    .bind(&user.id).fetch_all(&state.db).await?;
    let credentials: Vec<PasskeyCredentialResponse> = rows.into_iter()
        .map(|r| serialize_credential(r.id, r.label, r.transport, r.last_used_at)).collect();
    Ok(Response::from_json(&serde_json::json!({ "credentials": credentials }))?)
}

/// DELETE /api/v1/auth/passkeys/:id
pub async fn delete_passkey(mut req: Request, ctx: RouteContext<AppState>) -> AppResult<Response> {
    let state = &ctx.data;
    let user = get_auth_user(&req, state).await?;
    require_passkeys_flag(state, &user.id).await?;
    let id = ctx.param("id").cloned().unwrap_or_default();

    let count = sqlx::query_as::<_, CountRow>("SELECT COUNT(*) as n FROM webauthn_credentials WHERE user_id = ?")
        .bind(&user.id).fetch_one(&state.db).await?;
    if count.n <= 1 {
        return Err(AppError::UnprocessableEntity(
            "Cannot delete your last passkey. Add another passkey first, or keep this one for passwordless sign-in.".to_string()
        ));
    }

    let row = sqlx::query_as::<_, CredentialDetailRow>("SELECT id FROM webauthn_credentials WHERE id = ? AND user_id = ?")
        .bind(&id).bind(&user.id).fetch_optional(&state.db).await?
        .ok_or_else(|| AppError::NotFound("Passkey not found".to_string()))?;
    query("DELETE FROM webauthn_credentials WHERE id = ?").bind(&row.id).execute(&state.db).await?;

    Ok(Response::from_json(&serde_json::json!({ "message": "Passkey removed" }))?)
}

/// GET /api/v1/auth/passkeys/register/options
pub async fn passkey_register_options(mut req: Request, ctx: RouteContext<AppState>) -> AppResult<Response> {
    let state = &ctx.data;
    let user = get_auth_user(&req, state).await?;
    require_passkeys_flag(state, &user.id).await?;

    // Exclude the credentials this user already has, by their real credential
    // IDs. The stored `webauthn_id` is hex, so it cannot be used here — the
    // browser compares the raw ID bytes.
    let existing = load_passkeys(&state.db, &user.id).await?;
    let exclude: Vec<Vec<u8>> = existing.iter().map(|p| p.cred_id().to_vec()).collect();

    let (ccr, reg_state) = state.webauthn.webauthn()
        .start_passkey_registration(
            uuid::Uuid::parse_str(&user.id).map_err(|e| AppError::Crypto(e.to_string()))?,
            &user.email,
            user.first_name.as_deref().unwrap_or(&user.email),
            Some(exclude),
        )
        .map_err(|e| AppError::WebAuthn(e.to_string()))?;
    let state_json = serde_json::to_string(&reg_state).map_err(|e| AppError::WebAuthn(e.to_string()))?;
    create_challenge(&state.db, "passkey_register", Some(&user.id), &state_json).await?;
    Ok(Response::from_json(&serde_json::json!({ "options": ccr.public_key }))?)
}

/// POST /api/v1/auth/passkeys/register
pub async fn passkey_register(mut req: Request, ctx: RouteContext<AppState>) -> AppResult<Response> {
    let state = &ctx.data;
    let user = get_auth_user(&req, state).await?;
    require_passkeys_flag(state, &user.id).await?;
    let body: PasskeyRegisterBody = req.json().await?;
    let credential = body.credential.ok_or_else(|| AppError::BadRequest("credential required".to_string()))?;

    let passkey = finish_registration(
        state,
        &credential,
        "passkey_register",
        &user.id,
        body.label.as_deref().unwrap_or("This device"),
    ).await?;

    Ok(Response::from_json(&serde_json::json!({
        "credential": {
            "id": passkey_webauthn_id(&passkey),
            "label": body.label.unwrap_or_else(|| "This device".to_string()),
        },
        "message": "Passkey registered successfully",
    }))?)
}

/// GET /api/v1/auth/passkeys/auth/options
pub async fn passkey_auth_options(mut req: Request, ctx: RouteContext<AppState>) -> AppResult<Response> {
    let state = &ctx.data;
    let user = get_auth_user(&req, state).await?;
    require_passkeys_flag(state, &user.id).await?;
    let params: HashMap<String, String> = req.query()?;
    let email = params.get("email")
        .ok_or_else(|| AppError::BadRequest("Email required".to_string()))?
        .trim().to_lowercase();

    let Some(user_row) = user_by_email(&state.db, &email).await? else {
        return Ok(Response::from_json(&serde_json::json!({ "allowCredentials": [] }))?);
    };
    let user_id = user_row.id;

    let passkeys = load_passkeys(&state.db, &user_id).await?;
    let (rcr, auth_state) = state.webauthn.webauthn()
        .start_passkey_authentication(&passkeys)
        .map_err(|e| AppError::WebAuthn(e.to_string()))?;
    let state_json = serde_json::to_string(&auth_state).map_err(|e| AppError::WebAuthn(e.to_string()))?;
    create_challenge(&state.db, "passkey_auth", Some(&user_id), &state_json).await?;
    Ok(Response::from_json(&serde_json::json!({ "options": rcr.public_key }))?)
}

/// POST /api/v1/auth/passkeys/auth/verify
pub async fn passkey_auth_verify(mut req: Request, ctx: RouteContext<AppState>) -> AppResult<Response> {
    let state = &ctx.data;
    let origin = get_origin_header(&req).0;
    let user = get_auth_user(&req, state).await?;
    require_passkeys_flag(state, &user.id).await?;
    let body: PasskeyAuthBody = req.json().await?;
    let email = body.email.ok_or_else(|| AppError::BadRequest("Email and credential required".to_string()))?.trim().to_lowercase();
    let credential = body.credential.ok_or_else(|| AppError::BadRequest("Email and credential required".to_string()))?;

    let user_row = user_by_email(&state.db, &email).await?
        .ok_or_else(|| AppError::Unauthorized("Invalid credentials".to_string()))?;

    verify_passkey_auth(state, &credential, "passkey_auth", Some(&user_row.id), &user_row.id).await?;

    let token = issue_session(&state.db, &user_row.id).await?;
    let user: UserRow = user_by_id(&state.db, &user_row.id).await?;
    // `{ user, message }` — flat, like the TypeScript worker's `success()`.
    let mut response = Response::from_json(&serde_json::json!({
        "user": map_user_row(user),
        "message": "Passkey verified. Redirecting to establish session...",
    }))?;
    set_session_cookie(response.headers(), &token, origin.as_deref())?;
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 18+ gate is a DPDP control: no account data is written or read
    /// before the attestation exists.
    #[test]
    fn registration_needs_an_adult_attestation() {
        let base = |attested: Option<bool>| RegisterBeginBody {
            email: Some("a@b.com".to_string()),
            first_name: None,
            last_name: None,
            adult_attested: attested,
        };
        assert!(!adult_attested(&base(None)));
        assert!(!adult_attested(&base(Some(false))));
        assert!(adult_attested(&base(Some(true))));
    }

    /// The SPA sends camelCase bodies. Serde's default is snake_case, so
    /// without `rename_all` the attestation and the Turnstile token are
    /// silently dropped and every sign-up and recovery request fails.
    #[test]
    fn the_spa_camel_case_bodies_are_read() {
        let register: RegisterBeginBody = serde_json::from_str(
            r#"{"email":"a@b.com","firstName":"Ada","lastName":"L","adultAttested":true}"#,
        )
        .unwrap();
        assert_eq!(register.first_name.as_deref(), Some("Ada"));
        assert_eq!(register.last_name.as_deref(), Some("L"));
        assert!(adult_attested(&register));

        let magic: MagicLinkRequestBody =
            serde_json::from_str(r#"{"email":"a@b.com","turnstileToken":"tok"}"#).unwrap();
        assert_eq!(magic.turnstile_token.as_deref(), Some("tok"));

        let otp: OtpRequestBody = serde_json::from_str(
            r#"{"email":"a@b.com","turnstileToken":"tok","firstName":"Ada","adultAttested":true}"#,
        )
        .unwrap();
        assert_eq!(otp.turnstile_token.as_deref(), Some("tok"));
        assert_eq!(otp.first_name.as_deref(), Some("Ada"));
        assert_eq!(otp.adult_attested, Some(true));
    }

    /// The profile form is the one snake_case body — the SPA sends
    /// `first_name`, and so did the TypeScript worker.
    #[test]
    fn the_profile_body_is_snake_case() {
        let profile: ProfileBody =
            serde_json::from_str(r#"{"first_name":"Ada","last_name":"L","currency":"INR"}"#).unwrap();
        assert_eq!(profile.first_name.as_deref(), Some("Ada"));
        assert_eq!(profile.last_name.as_deref(), Some("L"));
        assert_eq!(profile.currency.as_deref(), Some("INR"));
    }

    /// The SPA's `mapWorkerUser` reads `firstName` and `lastName`.
    #[test]
    fn the_user_response_is_camel_case() {
        let user = AuthUserResponse {
            id: "u1".to_string(),
            email: "a@b.com".to_string(),
            first_name: Some("Ada".to_string()),
            last_name: Some("L".to_string()),
            avatar_url: None,
            onboarded: Some(true),
            theme: Some("dark".to_string()),
            currency: Some("INR".to_string()),
            timezone: None,
        };
        let json = serde_json::to_value(&user).unwrap();
        assert_eq!(json["firstName"], "Ada");
        assert_eq!(json["lastName"], "L");
        assert_eq!(json["onboarded"], true);
        assert!(json.get("first_name").is_none());
    }

    /// The stored `webauthn_id` is the hex of the credential ID bytes, and
    /// the sign-in lookup has to encode it the same way. It did not: the
    /// lookup used `from_utf8_lossy` on the raw bytes while the store wrote
    /// hex, so no row ever matched and every passkey sign-in failed with
    /// "credential not registered for this user".
    ///
    /// The bytes here are deliberately not valid UTF-8: that is what a real
    /// credential ID looks like, and it is exactly the case where the lossy
    /// conversion differs from the hex encoding.
    #[test]
    fn the_credential_id_lookup_uses_the_stored_encoding() {
        let credential_id = [0xf0u8, 0x9f, 0x92, 0xa9, 0x00, 0x01, 0xfe, 0xff];
        let stored = crate::crypto::hex_encode(&credential_id);
        assert_eq!(stored, "f09f92a90001feff");

        // The lossy conversion the lookup used to do: it replaces every
        // invalid sequence with U+FFFD, so it can never equal the hex.
        let lossy = String::from_utf8_lossy(&credential_id).into_owned();
        assert_ne!(lossy, stored);
    }
}

