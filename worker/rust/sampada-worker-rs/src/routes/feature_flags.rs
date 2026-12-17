// Feature Flags route — GET /api/v1/feature_flags
// Returns per-user feature flags from settings table.

use crate::extractors::get_auth_user;
use crate::middleware::with_cors;
use crate::middleware::check_origin;
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use worker::{Request, Response, Result, RouteContext};

const FEATURE_FLAGS: &[&str] = &["pdf_import", "recurring_detection", "passkeys"];

async fn feature_flag_enabled(env: &worker::Env, key: &str, user_id: &str) -> Result<bool, worker::Error> {
    let db = env.d1("DB")?;
    let row = db
        .prepare("SELECT value FROM settings WHERE user_id = ? AND key = ?")
        .bind(&[user_id.into(), format!("{}_enabled", key).into()])?
        .first::<serde_json::Value>(None)
        .await?;
    Ok(row.map(|r| r.get("value").and_then(|v| v.as_str()) != Some("off")).unwrap_or(true))
}

pub async fn feature_flags_show(
    req: worker::Request,
    ctx: worker::RouteContext<crate::state::AppState>,
) -> crate::error::AppResult<worker::Response> {
    let origin = crate::routes::get_origin_header(&req).0;
    if let Err(e) = crate::middleware::check_origin(&req, &ctx.data) {
        return Err(crate::error::AppError::Forbidden(e.to_string()));
    }

    let user = crate::extractors::get_auth_user(&req, &ctx.data).await
        .map_err(|e| crate::error::AppError::Internal(e.to_string()))?;

    let mut flags = std::collections::HashMap::new();
    for key in FEATURE_FLAGS {
        let enabled = feature_flag_enabled(&ctx.env, key, &user.id).await.unwrap_or(true);
        flags.insert(key.to_string(), enabled);
    }

    let response = serde_json::json!({ "flags": flags });
    let response = worker::Response::from_json(&response)?;
    Ok(crate::middleware::with_cors(response, origin.as_deref()))
}
