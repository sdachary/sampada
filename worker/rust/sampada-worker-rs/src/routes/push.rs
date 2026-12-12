//! Push Subscriptions routes — index, create, destroy, vapid_public_key.
//! Ported from worker/src/api/push.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::random_uuid;
use crate::util::{now_iso};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};

#[derive(Deserialize)]
struct PushBody {
    endpoint: Option<String>,
    keys: Option<PushKeys>,
    expiration_time: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct PushKeys {
    p256dh: Option<String>,
    auth: Option<String>,
}

#[derive(Serialize)]
pub struct PushSubscriptionResponse {
    id: String,
    endpoint: String,
}

pub async fn push_subscriptions_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let rows = query_as::<_, (String, String)>(
        "SELECT id, endpoint FROM push_subscriptions WHERE user_id = ?",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let out: Vec<_> = rows.into_iter().map(|(id, endpoint)| serde_json::json!({ "id": id, "endpoint": endpoint })).collect();
    Ok(Response::from_json(&serde_json::json!({ "data": out }))?)
}

pub async fn push_subscriptions_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: PushBody = req.json().await?;

    let mut missing = Vec::new();
    if body.endpoint.is_none() { missing.push("Endpoint can't be blank".into()); }
    let p256dh = body.keys.as_ref().and_then(|k| k.p256dh.clone());
    let auth = body.keys.as_ref().and_then(|k| k.auth.clone());
    if p256dh.is_none() { missing.push("P256dh can't be blank".into()); }
    if auth.is_none() { missing.push("Auth can't be blank".into()); }

    let endpoint = body.endpoint.unwrap_or_default();

    // Check for existing endpoint (global uniqueness)
    let existing: Option<(String, String)> = query_as(
        "SELECT id, user_id FROM push_subscriptions WHERE endpoint = ?",
    )
    .bind(&endpoint)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    if existing.is_some() && existing.as_ref().unwrap().1 != *user_id {
        missing.push("Endpoint has already been taken".into());
    }

    if !missing.is_empty() {
        return Err(AppError::ValidationFailed(missing));
    }

    // Time.zone.at(ms.to_i) — second precision
    let expires_at = body.expiration_time
        .and_then(|v| v.as_f64())
        .map(|ms| {
            let secs = (ms / 1000.0).floor() as i64;
            chrono::DateTime::<chrono::Utc>::from_timestamp(secs, 0)
                .unwrap_or_else(|| chrono::Utc::now())
                .to_rfc3339()
        });

    let user_agent = req.headers().get("User-Agent").ok().flatten();

    let now = now_iso();

    if let Some((existing_id, _)) = existing {
        // Update existing
        query(
            "UPDATE push_subscriptions SET p256dh = ?, auth = ?, user_agent = ?, expires_at = ? WHERE id = ?",
        )
        .bind(p256dh.unwrap())
        .bind(auth.unwrap())
        .bind(user_agent)
        .bind(expires_at)
        .bind(&existing_id)
        .execute(db)
        .await
        .map_err(AppError::Database)?;

        Ok(Response::from_json(&serde_json::json!({
            "id": existing_id,
            "message": "Push subscription registered",
        }))?)
    } else {
        // Create new
        let id = random_uuid();
        query(
            "INSERT INTO push_subscriptions (id, user_id, endpoint, p256dh, auth, user_agent, expires_at, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(user_id)
        .bind(&endpoint)
        .bind(p256dh.unwrap())
        .bind(auth.unwrap())
        .bind(user_agent)
        .bind(expires_at)
        .bind(&now)
        .execute(db)
        .await
        .map_err(AppError::Database)?;

        Ok(Response::from_json(&serde_json::json!({
            "id": id,
            "message": "Push subscription registered",
        }))?)
    }
}

pub async fn push_subscriptions_destroy(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let subscription_id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let row: Option<(String,)> = query_as(
        "SELECT id FROM push_subscriptions WHERE id = ? AND user_id = ?",
    )
    .bind(&subscription_id)
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    if row.is_none() {
        return Err(AppError::NotFound("Record not found".into()));
    }

    query("DELETE FROM push_subscriptions WHERE id = ?")
        .bind(&subscription_id)
        .execute(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&serde_json::json!({
        "message": "Push subscription removed",
    }))?)
}

pub async fn push_vapid_public_key(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let vapid_public_key = ctx.env.var("VAPID_PUBLIC_KEY").ok().map(|s| s.to_string()).unwrap_or_default();
    Ok(Response::from_json(&serde_json::json!({ "public_key": vapid_public_key }))?)
}