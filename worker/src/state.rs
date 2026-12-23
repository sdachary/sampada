//! Application state shared across all handlers.

use std::sync::Arc;
use crate::config::Config;
use crate::db::DbPool;
use crate::email::EmailClient;
use crate::rate_limit::RateLimiter;
use crate::webauthn::WebAuthnState;

/// Shared application state.
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub db: DbPool,
    pub email: Arc<crate::email::EmailClient>,
    pub rate_limiter: Arc<crate::rate_limit::RateLimiter>,
    pub webauthn: Arc<crate::webauthn::WebAuthnState>,
}

impl AppState {
    /// Create a new application state with the given database pool.
    /// The D1 binding is injected from the Cloudflare Workers runtime.
    pub fn new(config: Config, db: crate::db::DbPool) -> Result<Self, anyhow::Error> {
        let config = Arc::new(config);
        let email = Arc::new(crate::email::EmailClient::new(
            config.resend_api_key.clone(),
            config.email_from.clone(),
        ));
        let rate_limiter = Arc::new(crate::rate_limit::RateLimiter::new(config.rate_limit_per_minute));
        let webauthn = Arc::new(crate::webauthn::WebAuthnState::new(&config)?);

        Ok(Self {
            config,
            db,
            email,
            rate_limiter,
            webauthn,
        })
    }
}