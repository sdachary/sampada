//! Configuration for the Sampada worker.

use figment::{Figment, providers::Env};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    /// Environment name (production, staging, development)
    pub environment: String,

    /// Relying Party ID for WebAuthn
    pub rp_id: String,

    /// Relying Party Name for WebAuthn
    pub rp_name: String,

    /// Allowed origins for CORS and origin guard
    #[serde(default)]
    pub allowed_origins: String,

    /// Turnstile secret key for bot protection
    #[serde(default)]
    pub turnstile_secret_key: Option<String>,

    /// Resend API key for email
    #[serde(default)]
    pub resend_api_key: Option<String>,

    /// Sender used for transactional email
    #[serde(default)]
    pub email_from: Option<String>,

    /// VAPID keys for push notifications
    #[serde(default)]
    pub vapid_public_key: Option<String>,
    #[serde(default)]
    pub vapid_private_key: Option<String>,
    #[serde(default)]
    pub vapid_subject: Option<String>,

    /// Database backup enabled flag
    #[serde(default)]
    pub database_backup_enabled: Option<String>,

    /// Session TTL in seconds (default: 30 days)
    #[serde(default = "default_session_ttl")]
    pub session_ttl_seconds: u64,

    /// Magic link TTL in milliseconds (default: 10 min)
    #[serde(default = "default_magic_link_ttl_ms")]
    pub magic_link_ttl_ms: u64,

    /// OTP TTL in milliseconds (default: 10 min)
    #[serde(default = "default_otp_ttl_ms")]
    pub otp_ttl_ms: u64,

    /// Rate limit: max attempts per IP per minute
    #[serde(default = "default_rate_limit")]
    pub rate_limit_per_minute: u32,

    /// Cookie signing key (for signed cookies)
    #[serde(default)]
    pub cookie_signing_key: Option<String>,

    /// Bearer token for the A8 D1 probe endpoint (Gatus)
    #[serde(default)]
    pub d1_probe_token: Option<String>,

    /// Embedding API URL (for finance-embeddings tunnel)
    #[serde(default)]
    pub embedding_api_url: Option<String>,

    /// Embedding API key (for finance-embeddings tunnel)
    #[serde(default)]
    pub embedding_api_key: Option<String>,
}

fn default_session_ttl() -> u64 {
    30 * 24 * 60 * 60 // 30 days
}

fn default_magic_link_ttl_ms() -> u64 {
    10 * 60 * 1000 // 10 minutes
}

fn default_otp_ttl_ms() -> u64 {
    10 * 60 * 1000 // 10 minutes
}

fn default_rate_limit() -> u32 {
    10
}

impl Config {
    /// Load configuration from OS environment variables (native/test use only).
    pub fn from_env() -> Result<Self, figment::Error> {
        Figment::new()
            .merge(Env::raw())
            .extract()
    }

    /// Load configuration from Cloudflare Worker bindings.
    /// `std::env` is empty in wasm, so figment's `Env::raw()` cannot see
    /// wrangler.toml `[vars]` or secrets — they arrive through `worker::Env`.
    pub fn from_worker_env(env: &worker::Env) -> Self {
        fn s(env: &worker::Env, key: &str) -> Option<String> {
            env.var(key).ok().map(|v| v.to_string())
        }
        fn num<T: std::str::FromStr>(env: &worker::Env, key: &str, default: T) -> T {
            s(env, key).and_then(|v| v.parse().ok()).unwrap_or(default)
        }

        let defaults = Self::default();
        Self {
            environment: s(env, "ENVIRONMENT").unwrap_or(defaults.environment),
            rp_id: s(env, "RP_ID").unwrap_or(defaults.rp_id),
            rp_name: s(env, "RP_NAME").unwrap_or(defaults.rp_name),
            allowed_origins: s(env, "ALLOWED_ORIGINS").unwrap_or(defaults.allowed_origins),
            turnstile_secret_key: s(env, "TURNSTILE_SECRET_KEY"),
            resend_api_key: s(env, "RESEND_API_KEY"),
            email_from: s(env, "EMAIL_FROM"),
            vapid_public_key: s(env, "VAPID_PUBLIC_KEY"),
            vapid_private_key: s(env, "VAPID_PRIVATE_KEY"),
            vapid_subject: s(env, "VAPID_SUBJECT"),
            database_backup_enabled: s(env, "DATABASE_BACKUP_ENABLED"),
            session_ttl_seconds: num(env, "SESSION_TTL_SECONDS", defaults.session_ttl_seconds),
            magic_link_ttl_ms: num(env, "MAGIC_LINK_TTL_MS", defaults.magic_link_ttl_ms),
            otp_ttl_ms: num(env, "OTP_TTL_MS", defaults.otp_ttl_ms),
            rate_limit_per_minute: num(env, "RATE_LIMIT_PER_MINUTE", defaults.rate_limit_per_minute),
            cookie_signing_key: s(env, "COOKIE_SIGNING_KEY"),
            d1_probe_token: s(env, "D1_PROBE_TOKEN"),
            embedding_api_url: s(env, "EMBEDDING_API_URL"),
            embedding_api_key: s(env, "EMBEDDING_API_KEY"),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            environment: "development".to_string(),
            rp_id: "localhost".to_string(),
            rp_name: "Sampada".to_string(),
            allowed_origins: "http://localhost:5173".to_string(),
            turnstile_secret_key: None,
            resend_api_key: None,
            email_from: None,
            vapid_public_key: None,
            vapid_private_key: None,
            vapid_subject: None,
            database_backup_enabled: None,
            session_ttl_seconds: default_session_ttl(),
            magic_link_ttl_ms: default_magic_link_ttl_ms(),
            otp_ttl_ms: default_otp_ttl_ms(),
            rate_limit_per_minute: default_rate_limit(),
            cookie_signing_key: None,
            d1_probe_token: None,
            embedding_api_url: None,
            embedding_api_key: None,
        }
    }
}