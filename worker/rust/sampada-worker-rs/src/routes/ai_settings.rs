//! AI Settings routes — show, update, destroy (singular resource).
//! Ported from worker/src/api/ai_settings.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::random_uuid;
use crate::util::{now_iso};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};
use std::collections::HashMap;

const PRESETS: &[(&str, &str, &str)] = &[
    ("openai", "https://api.openai.com/v1", "gpt-4o-mini"),
    ("gemini", "https://generativelanguage.googleapis.com/v1beta/openai/", "gemini-1.5-flash"),
    ("grok", "https://api.x.ai/v1", "grok-beta"),
    ("openrouter", "https://openrouter.ai/api/v1", "openai/gpt-4o-mini"),
];

#[derive(Serialize)]
pub struct AiSettingsResponse {
    provider: Option<String>,
    configured: bool,
    key_present: bool,
    model: String,
    uri: String,
    presets: HashMap<String, PresetResponse>,
}

#[derive(Serialize)]
pub struct PresetResponse {
    uri: String,
    model: String,
}

#[derive(Deserialize)]
struct UpdateAiSettingsBody {
    provider: Option<String>,
    api_key: Option<String>,
    uri: Option<String>,
    model: Option<String>,
}

fn preset_map() -> HashMap<String, PresetResponse> {
    PRESETS.iter().map(|(k, uri, model)| {
        (k.to_string(), PresetResponse { uri: uri.to_string(), model: model.to_string() })
    }).collect()
}

async fn configured_for(
    db: &crate::db::DbPool,
    user_id: &str,
) -> AppResult<(Option<String>, bool, bool, String, String)> {
    let provider: Option<(String,)> = query_as("SELECT value FROM settings WHERE user_id = ? AND key = 'ai_provider'")
        .bind(user_id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;
    let api_key: Option<(String,)> = query_as("SELECT value FROM settings WHERE user_id = ? AND key = 'ai_api_key'")
        .bind(user_id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;
    let ai_uri: Option<(String,)> = query_as("SELECT value FROM settings WHERE user_id = ? AND key = 'ai_uri'")
        .bind(user_id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;
    let ai_model: Option<(String,)> = query_as("SELECT value FROM settings WHERE user_id = ? AND key = 'ai_model'")
        .bind(user_id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    let provider_val = provider.map(|r| r.0);
    let preset = provider_val.as_ref()
        .and_then(|p| PRESETS.iter().find(|(k, _, _)| k.eq_ignore_ascii_case(p)))
        .unwrap_or(&PRESETS[0]);
    let uri = ai_uri.map(|r| r.0).unwrap_or_else(|| preset.1.to_string());
    let model = ai_model.map(|r| r.0).unwrap_or_else(|| preset.2.to_string());
    let configured = provider_val.is_some() && api_key.is_some() && !uri.is_empty() && !model.is_empty();
    let key_present = api_key.is_some();

    Ok((provider_val, configured, key_present, model, uri))
}

async fn set_setting(
    db: &crate::db::DbPool,
    user_id: &str,
    key: &str,
    value: Option<String>,
) -> AppResult<()> {
    let now = now_iso();
    if let Some(v) = value {
        let existing: Option<(String,)> = query_as("SELECT id FROM settings WHERE user_id = ? AND key = ?")
            .bind(user_id)
            .bind(key)
            .fetch_optional(db)
            .await
            .map_err(AppError::Database)?;
        if let Some((id,)) = existing {
            query("UPDATE settings SET value = ?, updated_at = ? WHERE id = ?")
                .bind(&v)
                .bind(&now)
                .bind(&id)
                .execute(db)
                .await
                .map_err(AppError::Database)?;
        } else {
            query("INSERT INTO settings (id, key, value, user_id, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?)")
                .bind(random_uuid())
                .bind(key)
                .bind(&v)
                .bind(user_id)
                .bind(&now)
                .bind(&now)
                .execute(db)
                .await
                .map_err(AppError::Database)?;
        }
    } else {
        query("DELETE FROM settings WHERE user_id = ? AND key = ?")
            .bind(user_id)
            .bind(key)
            .execute(db)
            .await
            .map_err(AppError::Database)?;
    }
    Ok(())
}

pub async fn ai_settings_show(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let (provider, configured, key_present, model, uri) = configured_for(db, user_id).await?;
    let presets = preset_map();

    Ok(Response::from_json(&AiSettingsResponse {
        provider,
        configured,
        key_present,
        model,
        uri,
        presets,
    })?)
}

pub async fn ai_settings_update(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let provider = body.get("provider").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
    let preset = PRESETS.iter().find(|(k, _, _)| k.eq_ignore_ascii_case(&provider));
    if preset.is_none() {
        return Err(AppError::ValidationFailed(vec![
            format!("Unsupported provider — choose: {}", PRESETS.iter().map(|(k, _, _)| *k).collect::<Vec<_>>().join(", "))
        ]));
    }
    let (_, preset_uri, preset_model) = preset.unwrap();

    let api_key = body.get("api_key").and_then(|v| v.as_str()).map(|s| s.to_string());
    let uri = body.get("uri").and_then(|v| v.as_str()).unwrap_or(preset_uri).to_string();
    let model = body.get("model").and_then(|v| v.as_str()).unwrap_or(preset_model).to_string();

    set_setting(db, user_id, "ai_provider", Some(provider.clone())).await?;
    set_setting(db, user_id, "ai_api_key", api_key).await?;
    set_setting(db, user_id, "ai_uri", Some(uri)).await?;
    set_setting(db, user_id, "ai_model", Some(model)).await?;

    let (provider_out, configured, key_present, _, _) = configured_for(db, user_id).await?;
    Ok(Response::from_json(&serde_json::json!({
        "provider": provider_out,
        "configured": configured,
        "key_present": key_present,
    }))?)
}

pub async fn ai_settings_destroy(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    for key in ["ai_provider", "ai_api_key", "ai_uri", "ai_model"] {
        query("DELETE FROM settings WHERE user_id = ? AND key = ?")
            .bind(user_id)
            .bind(key)
            .execute(db)
            .await
            .map_err(AppError::Database)?;
    }

    Ok(Response::from_json(&serde_json::json!({ "configured": false }))?)
}