//! Conversations + Messages routes — conversation CRUD and nested messages.
//! Ported from worker/src/api/conversations.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::random_uuid;
use crate::jobs::queue::enqueue;
use crate::util::{now_iso, parse_metadata};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};

#[derive(sqlx::FromRow)]
struct ConversationRow {
    id: String,
    title: Option<String>,
    summary: Option<String>,
    created_at: String,
}

#[derive(sqlx::FromRow)]
struct MessageRow {
    id: String,
    role: String,
    content: String,
    metadata: Option<String>,
    created_at: String,
}

#[derive(Serialize)]
pub struct ConversationResponse {
    id: String,
    title: Option<String>,
    summary: Option<String>,
    created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    messages: Option<Vec<MessageResponse>>,
}

#[derive(Serialize)]
pub struct MessageResponse {
    id: String,
    role: String,
    content: String,
    metadata: Option<serde_json::Value>,
    created_at: Option<String>,
}

const MESSAGE_ROLES: &[&str] = &["user", "assistant", "system"];

fn conversation_json(c: &ConversationRow) -> ConversationResponse {
    ConversationResponse {
        id: c.id.clone(),
        title: c.title.clone(),
        summary: c.summary.clone(),
        created_at: c.created_at.clone(),
        messages: None,
    }
}

fn message_json(m: &MessageRow) -> MessageResponse {
    MessageResponse {
        id: m.id.clone(),
        role: m.role.clone(),
        content: m.content.clone(),
        metadata: parse_metadata(m.metadata.as_deref()),
        created_at: Some(m.created_at.clone()),
    }
}

async fn scoped_conversation(
    db: &crate::db::DbPool,
    conversation_id: &str,
    user_id: &str,
) -> AppResult<Option<ConversationRow>> {
    let row: Option<ConversationRow> = query_as(
        "SELECT id, title, summary, created_at FROM conversations WHERE id = ? AND user_id = ?",
    )
    .bind(conversation_id)
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;
    Ok(row)
}

pub async fn conversations_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let rows = query_as(
        "SELECT id, title, summary, created_at FROM conversations WHERE user_id = ? ORDER BY created_at DESC",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let out: Vec<_> = rows.iter().map(conversation_json).collect();
    Ok(Response::from_json(&out)?)
}

pub async fn conversations_show(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let conversation_id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let conv = scoped_conversation(db, &conversation_id, &user.id).await?;
    let Some(conv) = conv else { return Err(AppError::NotFound("Record not found".into())); };

    let messages = query_as(
        "SELECT id, role, content, metadata, created_at FROM messages WHERE conversation_id = ? ORDER BY created_at ASC",
    )
    .bind(&conv.id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let mut response = conversation_json(&conv);
    response.messages = Some(messages.iter().map(message_json).collect());
    Ok(Response::from_json(&response)?)
}

#[derive(Deserialize)]
struct CreateConversationBody {
    title: Option<String>,
    summary: Option<String>,
}

pub async fn conversations_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let title = body.get("title").and_then(|v| v.as_str()).map(|s| s.trim()).filter(|s| !s.is_empty());
    let summary = body.get("summary").and_then(|v| v.as_str());

    if title.is_none() {
        return Err(AppError::ValidationFailed(vec!["Title can't be blank".into()]));
    }

    let now = now_iso();
    let id = random_uuid();

    query(
        "INSERT INTO conversations (id, title, summary, created_at, updated_at, user_id) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(title.unwrap())
    .bind(summary)
    .bind(&now)
    .bind(&now)
    .bind(user_id)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    let conv = ConversationRow {
        id,
        title: title.map(|s| s.to_string()),
        summary: summary.map(|s| s.to_string()),
        created_at: now,
    };

    Ok(Response::from_json(&conversation_json(&conv))?.with_status(201))
}

pub async fn conversations_destroy(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let conversation_id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let conv = scoped_conversation(db, &conversation_id, &user.id).await?;
    let Some(conv) = conv else { return Err(AppError::NotFound("Record not found".into())); };

    // D1 has no ON DELETE CASCADE — mirror has_many :messages, dependent: :destroy
    query("DELETE FROM messages WHERE conversation_id = ?")
        .bind(&conv.id)
        .execute(db)
        .await
        .map_err(AppError::Database)?;
    query("DELETE FROM conversations WHERE id = ?")
        .bind(&conv.id)
        .execute(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::empty()?.with_status(204))
}

// ---- nested messages -------------------------------------------------------

pub async fn messages_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let conversation_id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let conv = scoped_conversation(db, &conversation_id, &user.id).await?;
    let Some(conv) = conv else { return Err(AppError::NotFound("Record not found".into())); };

    let rows = query_as(
        "SELECT id, role, content, metadata, created_at FROM messages WHERE conversation_id = ? ORDER BY created_at ASC",
    )
    .bind(&conv.id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let mut json: Vec<serde_json::Value> = rows.iter().map(|m| serde_json::to_value(message_json(m)).unwrap()).collect();
    // MessagesController#index: an unanswered user prompt gets a transient
    // placeholder so the SPA keeps polling until the assistant reply lands.
    if let Some(last) = rows.last() {
        if last.role == "user" {
            json.push(serde_json::json!({
                "id": "pending",
                "role": "assistant",
                "content": "…",
                "metadata": { "pending": true },
                "created_at": null,
            }));
        }
    }
    Ok(Response::from_json(&json)?)
}

#[derive(Deserialize)]
struct CreateMessageBody {
    role: Option<String>,
    content: Option<String>,
    metadata: Option<serde_json::Value>,
}

pub async fn messages_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let conversation_id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let conv = scoped_conversation(db, &conversation_id, &user.id).await?;
    let Some(conv) = conv else { return Err(AppError::NotFound("Record not found".into())); };

    let body: serde_json::Value = req.json().await?;
    let role = body.get("role").and_then(|v| v.as_str()).unwrap_or("user");
    if !MESSAGE_ROLES.contains(&role) {
        return Err(AppError::ValidationFailed(vec!["Invalid role".into()]));
    }
    let content = body.get("content").and_then(|v| v.as_str()).unwrap_or("").trim();
    if content.is_empty() {
        return Err(AppError::ValidationFailed(vec!["Content can't be blank".into()]));
    }
    let metadata = body.get("metadata").and_then(|v| v.as_object()).cloned().unwrap_or_default();

    let now = now_iso();
    let id = random_uuid();

    query(
        "INSERT INTO messages (id, conversation_id, role, content, metadata, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&conv.id)
    .bind(role)
    .bind(content)
    .bind(serde_json::to_string(&metadata).unwrap())
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    if role == "user" {
        enqueue(&ctx.env, "ai_response", &serde_json::json!({ "conversation_id": conv.id })).await?;
    }

    Ok(Response::from_json(&serde_json::json!({
        "id": id,
        "role": role,
        "content": content,
        "metadata": metadata,
        "created_at": now,
    }))?.with_status(201))
}