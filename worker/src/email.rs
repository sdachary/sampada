//! Email via Resend's REST API (plain fetch, no SDK).
//! Mirrors the TypeScript worker: missing configuration means "not sent", never
//! silent success.

use crate::error::AppResult;

pub struct EmailClient {
    resend_api_key: Option<String>,
    email_from: Option<String>,
}

impl EmailClient {
    pub fn new(resend_api_key: Option<String>, email_from: Option<String>) -> Self {
        Self {
            resend_api_key,
            email_from,
        }
    }

    pub async fn send(&self, to: &str, subject: &str, text: &str) -> AppResult<bool> {
        let (Some(key), Some(from)) = (&self.resend_api_key, &self.email_from) else {
            worker::console_log!("email skipped (email not configured): {}", subject);
            return Ok(false);
        };

        let ok = crate::http::post_json_bearer(
            "https://api.resend.com/emails",
            key,
            serde_json::json!({
                "from": from,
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
