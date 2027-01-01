//! API Credentials routes — index, create, update, destroy (singular resource).
//! Ported from worker/src/api/api_credentials.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::random_uuid;
use crate::util::{now_iso};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};

#[derive(sqlx::FromRow)]
struct CredentialRow {
    id: i64,
    provider: String,
    label: Option<String>,
}

#[derive(Serialize)]
pub struct CredentialResponse {
    id: i64,
    provider: String,
    label: Option<String>,
}

#[derive(Deserialize)]
struct CreateCredentialBody {
    provider: Option<String>,
    encrypted_value: Option<String>,
    label: Option<String>,
}

#[derive(Deserialize, Default)]
struct UpdateCredentialBody {
    provider: Option<String>,
    encrypted_value: Option<String>,
    label: Option<serde_json::Value>,
}

fn credential_json(c: &CredentialRow) -> CredentialResponse {
    CredentialResponse {
        id: c.id,
        provider: c.provider.clone(),
        label: c.label.clone(),
    }
}

pub async fn api_credentials_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let rows = query_as(
        "SELECT id, provider, label FROM api_credentials WHERE user_id = ?",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let out: Vec<_> = rows.iter().map(credential_json).collect();
    Ok(Response::from_json(&serde_json::json!({ "credentials": out }))?)
}

pub async fn api_credentials_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let source = body.get("api_credential").cloned().unwrap_or(body);

    let provider = source.get("provider").and_then(|v| v.as_str());
    let encrypted_value = source.get("encrypted_value").and_then(|v| v.as_str());

    let mut errs = Vec::new();
    if provider.is_none() { errs.push("Provider can't be blank".into()); }
    if encrypted_value.is_none() { errs.push("Encrypted value can't be blank".into()); }
    if !errs.is_empty() { return Err(AppError::ValidationFailed(errs)); }

    let provider = provider.unwrap();
    let encrypted_value = encrypted_value.unwrap();

    // Check for duplicate provider
    let dup: Option<(i64,)> = query_as(
        "SELECT id FROM api_credentials WHERE user_id = ? AND provider = ?",
    )
    .bind(user_id)
    .bind(provider)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;
    if dup.is_some() {
        return Err(AppError::ValidationFailed(vec!["Provider has already been taken".into()]));
    }

    let now = now_iso();
    query(
        "INSERT INTO api_credentials (user_id, provider, label, encrypted_value, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(provider)
    .bind(source.get("label").and_then(|v| v.as_str()))
    .bind(encrypted_value)
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    let row: Option<CredentialRow> = query_as(
        "SELECT id, provider, label FROM api_credentials WHERE user_id = ? AND provider = ?",
    )
    .bind(user_id)
    .bind(provider)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    Ok(Response::from_json(&serde_json::json!({ "credential": credential_json(&row.unwrap()) }))?.with_status(201))
}

pub async fn api_credentials_update(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let credential_id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let source = body.get("api_credential").cloned().unwrap_or(body);

    let existing: Option<CredentialRow> = query_as(
        "SELECT id, provider, label FROM api_credentials WHERE id = ? AND user_id = ?",
    )
    .bind(&credential_id)
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;
    let Some(existing) = existing else { return Err(AppError::NotFound("Record not found".into())); };

    let mut sets = Vec::new();
    let mut values: Vec<Option<String>> = Vec::new();

    if let Some(p) = source.get("provider").and_then(|v| v.as_str()) {
        sets.push("provider = ?".to_string());
        values.push(Some(p.to_string()));
    }
    if let Some(label_val) = source.get("label") {
        sets.push("label = ?".to_string());
        if label_val.is_null() {
            values.push(None);
        } else {
            values.push(Some(label_val.as_str().unwrap_or("").to_string()));
        }
    }
    if let Some(ev) = source.get("encrypted_value").and_then(|v| v.as_str()) {
        sets.push("encrypted_value = ?".to_string());
        values.push(Some(ev.to_string()));
    }

    if !sets.is_empty() {
        sets.push("updated_at = ?".to_string());
        values.push(Some(now_iso()));
        let sql = format!("UPDATE api_credentials SET {} WHERE id = ?", sets.join(", "));
        let mut q = query(&sql);
        for v in &values { q = q.bind(v); }
        q = q.bind(&credential_id);
        q.execute(db).await.map_err(AppError::Database)?;
    }

    let row: Option<CredentialRow> = query_as(
        "SELECT id, provider, label FROM api_credentials WHERE id = ? AND user_id = ?",
    )
    .bind(&credential_id)
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    Ok(Response::from_json(&serde_json::json!({ "credential": credential_json(&row.unwrap()) }))?)
}

pub async fn api_credentials_destroy(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let credential_id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let result = query("DELETE FROM api_credentials WHERE id = ? AND user_id = ?")
        .bind(&credential_id)
        .bind(user_id)
        .execute(db)
        .await
        .map_err(AppError::Database)?;

    if result.rows_affected == 0 {
        return Err(AppError::NotFound("Record not found".into()));
    }

    Ok(Response::empty()?.with_status(204))
}