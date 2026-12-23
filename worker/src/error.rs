//! Error types for the Sampada worker.

use worker::Response;
use thiserror::Error;

/// Application error types.
#[derive(Debug, Error)]
pub enum AppError {
    #[error("Unauthorized: {0}")]
    Unauthorized(String),

    #[error("Forbidden: {0}")]
    Forbidden(String),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Bad request: {0}")]
    BadRequest(String),

    #[error("Conflict: {0}")]
    Conflict(String),

    #[error("Unprocessable entity: {0}")]
    UnprocessableEntity(String),

    #[error("Too many requests: {0}")]
    TooManyRequests(String),

    #[error("Internal server error: {0}")]
    Internal(String),

    #[error("Bad gateway: {0}")]
    BadGateway(String),

    #[error("Service unavailable: {0}")]
    ServiceUnavailable(String),

    #[error("Not implemented: {0}")]
    NotImplemented(String),

    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("Worker error: {0}")]
    Worker(#[from] worker::Error),

    #[error("WebAuthn error: {0}")]
    WebAuthn(String),

    #[error("Email error: {0}")]
    Email(String),

    #[error("Crypto error: {0}")]
    Crypto(String),

    #[error("Configuration error: {0}")]
    Config(String),

    #[error("Validation failed: {0:?}")]
    ValidationFailed(Vec<String>),
}

/// Result type alias for the application.
pub type AppResult<T> = Result<T, AppError>;

impl AppError {
    /// Convert the error to an HTTP response.
    pub fn into_response(self) -> Response {
        let (status, error, message) = match &self {
            AppError::Unauthorized(msg) => (401, "unauthorized", Some(msg.clone())),
            AppError::Forbidden(msg) => (403, "forbidden", Some(msg.clone())),
            AppError::NotFound(msg) => (404, "not_found", Some(msg.clone())),
            AppError::BadRequest(msg) => (400, "bad_request", Some(msg.clone())),
            AppError::Conflict(msg) => (409, "conflict", Some(msg.clone())),
            AppError::UnprocessableEntity(msg) => (422, "unprocessable_entity", Some(msg.clone())),
            AppError::TooManyRequests(msg) => (429, "too_many_requests", Some(msg.clone())),
            AppError::Internal(msg) => (500, "internal_server_error", Some(msg.clone())),
            AppError::BadGateway(msg) => (502, "bad_gateway", Some(msg.clone())),
            AppError::ServiceUnavailable(msg) => (503, "service_unavailable", Some(msg.clone())),
            AppError::NotImplemented(msg) => (501, "not_implemented", Some(msg.clone())),
            AppError::Database(e) => {
                worker::console_error!("Database error: {}", e);
                (500, "internal_server_error", Some("A database error occurred".to_string()))
            }
            AppError::Serialization(e) => {
                worker::console_error!("Serialization error: {}", e);
                (500, "internal_server_error", Some("A serialization error occurred".to_string()))
            }
            AppError::Worker(e) => {
                worker::console_error!("Worker error: {}", e);
                (500, "internal_server_error", Some("An internal error occurred".to_string()))
            }
            AppError::WebAuthn(msg) => (400, "webauthn_error", Some(msg.clone())),
            AppError::Email(msg) => (502, "email_error", Some(msg.clone())),
            AppError::Crypto(msg) => (500, "crypto_error", Some(msg.clone())),
            AppError::Config(msg) => (500, "config_error", Some(msg.clone())),
            AppError::ValidationFailed(errs) => (422, "unprocessable_entity", Some(errs.join(", "))),
        };

        Response::builder()
            .with_status(status)
            .from_json(&serde_json::json!({ "error": error, "message": message }))
            .unwrap_or_else(|_| Response::error("Internal Server Error", 500).unwrap())
    }
}
