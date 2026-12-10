//! Email via Resend's REST API (plain fetch, no SDK).
//! Mirrors the TypeScript worker: no key means "not sent", never silent success.

use crate::error::AppResult;

pub const EMAIL_FROM: &str = "Sampada <hello@vayalabs.in>";

pub struct EmailClient {
    resend_api_key: Option<String>,
}

impl EmailClient {
    pub fn new(resend_api_key: Option<String>) -> Self {
        Self { resend_api_key }
    }

    pub async fn send(&self, to: &str, subject: &str, text: &str) -> AppResult<bool> {
        let Some(key) = &self.resend_api_key else {
            worker::console_log!("email skipped (no RESEND_API_KEY): {}", subject);
            return Ok(false);
        };

        let ok = crate::http::post_json_bearer(
            "https://api.resend.com/emails",
            key,
            serde_json::json!({
                "from": EMAIL_FROM,
                "to": to,
                "subject": subject,
                "text": text,
            }),
        )
        .await?;

        if !ok {
            worker::console_error!("email failed: {}", subject);
        }
        Ok(ok)
    }
}
