//! WebAuthn state management.

use crate::config::Config;
use crate::error::{AppError, AppResult};
use worker::Url;
use webauthn_rs::prelude::*;

pub struct WebAuthnState {
    webauthn: Webauthn,
}

impl WebAuthnState {
    pub fn new(config: &Config) -> AppResult<Self> {
        let rp_origin = Url::parse(&format!("https://{}", config.rp_id))
            .map_err(|e| AppError::Config(format!("Invalid RP ID URL: {}", e)))?;

        let mut builder = WebauthnBuilder::new(&config.rp_id, &rp_origin)
            .map_err(|e| AppError::WebAuthn(e.to_string()))?
            .rp_name(&config.rp_name);
        for origin in config.allowed_origins.split(',') {
            if let Ok(url) = Url::parse(origin.trim()) {
                builder = builder.append_allowed_origin(&url);
            }
        }

        Ok(Self { webauthn: builder.build().map_err(|e| AppError::WebAuthn(e.to_string()))? })
    }

    pub fn webauthn(&self) -> &Webauthn {
        &self.webauthn
    }
}
