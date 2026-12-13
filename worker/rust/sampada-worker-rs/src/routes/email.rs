//! Email via Resend's REST API (plain fetch, no SDK).
//! Ported from email.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct EmailMessage {
    pub to: String,
    pub subject: String,
    pub text: String,
}

pub const EMAIL_FROM: &str = "Sampada <hello@vayalabs.in>";

pub async fn send_email(env: &worker::Env, msg: &EmailMessage) -> AppResult<bool> {
    let api_key = env.var("RESEND_API_KEY").ok();
    if api_key.is_none() {
        println!("{}", serde_json::json!({ "email": "skipped (no RESEND_API_KEY)", "to": msg.to, "subject": msg.subject }));
        return Ok(false);
    }
    let api_key = api_key.unwrap();
    
    let client = reqwest::Client::new();
    let res = client.post("https://api.resend.com/emails")
        .bearer_auth(&api_key)
        .json(&serde_json::json!({
            "from": EMAIL_FROM,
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