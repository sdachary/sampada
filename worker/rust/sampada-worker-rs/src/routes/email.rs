//! Email via Resend's REST API (plain fetch, no SDK).
//! Ported from email.ts with Rails parity.

use crate::error::AppResult;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct EmailMessage {
    pub to: String,
    pub subject: String,
    pub text: String,
}

pub async fn send_email(env: &worker::Env, msg: &EmailMessage) -> AppResult<bool> {
    let api_key = env.var("RESEND_API_KEY").ok();
    let email_from = env.var("EMAIL_FROM").ok();
    let (Some(api_key), Some(email_from)) = (api_key, email_from) else {
        println!("{}", serde_json::json!({ "email": "skipped (email not configured)", "to": msg.to, "subject": msg.subject }));
        return Ok(false);
    };

    let client = reqwest::Client::new();
    let res = client.post("https://api.resend.com/emails")
        .bearer_auth(&api_key)
        .json(&serde_json::json!({
            "from": email_from.to_string(),
            "to": msg.to,
            "subject": msg.subject,
            "text": msg.text,
        }))
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await;

    match res {
        Ok(response) => {
            let status = response.status().as_u16();
            if !response.status().is_success() {
                println!("{}", serde_json::json!({ "email": "failed", "status": status, "subject": msg.subject }));
            }
            Ok(response.status().is_success())
        }
        Err(e) => {
            println!("{}", serde_json::json!({ "email": "failed", "error": e.to_string(), "subject": msg.subject }));
            Ok(false)
        }
    }
}
