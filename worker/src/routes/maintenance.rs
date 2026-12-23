//! Maintenance jobs: sync cleaner, statement-import cleanup, DPDP deletion
//! scheduling and nightly net-worth snapshots.
//! Ported from jobs/maintenance.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::crypto::random_uuid;
use crate::util::now_iso;
use crate::routes::data::{exchange_rate_sync, convert_amount};
use crate::routes::networth::write_snapshot;
use crate::jobs::queue::enqueue;
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};
use std::collections::HashMap;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const DEAD_LETTER_RETENTION_DAYS: i64 = 14;
const SESSION_PURGE_SQL: &str = "DELETE FROM sessions WHERE expires_at < ? OR revoked_at IS NOT NULL";
const DEAD_LETTER_PURGE_SQL: &str = "DELETE FROM job_queue WHERE processed_at < ? AND attempts >= max_attempts AND last_error IS NOT NULL";

pub async fn sync_cleaner(db: &crate::db::DbPool, now_iso: &str) -> AppResult<()> {
    let cutoff = chrono::Utc::now().checked_sub_signed(chrono::Duration::milliseconds(DAY_MS))
        .unwrap()
        .to_rfc3339();
    let stale: Option<(i64,)> = query_as("SELECT COUNT(*) AS n FROM exchange_rates WHERE fetched_at < ?")
        .bind(&cutoff)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;
    if stale.map(|r| r.0).unwrap_or(0) > 0 {
        exchange_rate_sync(db, now_iso).await?;
    }
    Ok(())
}

pub async fn cleanup_statement_imports(db: &crate::db::DbPool, now_iso: &str) -> AppResult<()> {
    let cutoff = chrono::Utc::now().checked_sub_signed(chrono::Duration::milliseconds(DAY_MS))
        .unwrap()
        .to_rfc3339();
    query("DELETE FROM statement_imports WHERE status IN ('done','failed') AND updated_at < ?")
        .bind(&cutoff)
        .execute(db)
        .await
        .map_err(AppError::Database)?;
    Ok(())
}

pub async fn purge_expired_sessions(db: &crate::db::DbPool, now_iso: &str) -> AppResult<()> {
    query(SESSION_PURGE_SQL)
        .bind(now_iso)
        .execute(db)
        .await
        .map_err(AppError::Database)?;
    Ok(())
}

pub fn dead_letter_cutoff(now: chrono::DateTime<chrono::Utc>) -> String {
    (now - chrono::Duration::days(DEAD_LETTER_RETENTION_DAYS)).to_rfc3339()
}

pub async fn purge_dead_letters(db: &crate::db::DbPool, now: chrono::DateTime<chrono::Utc>) -> AppResult<()> {
    let cutoff = dead_letter_cutoff(now);
    query(DEAD_LETTER_PURGE_SQL)
        .bind(&cutoff)
        .execute(db)
        .await
        .map_err(AppError::Database)?;
    Ok(())
}

pub async fn check_deletions(db: &crate::db::DbPool, env: &worker::Env, now_iso: &str) -> AppResult<()> {
    let due = query_as::<_, (String,)>(
        "SELECT id FROM deletion_requests WHERE status = 'pending' AND scheduled_for <= ?"
    )
    .bind(now_iso)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    for (id,) in due {
        enqueue(env, "process_deletion", &serde_json::json!({ "request_id": id })).await?;
    }
    Ok(())
}

pub async fn net_worth_snapshot(db: &crate::db::DbPool, now_iso: &str) -> AppResult<()> {
    let today = &now_iso[..10];
    let users = query_as::<_, (String, Option<String>)>(
        "SELECT id, currency FROM users WHERE deleted_at IS NULL"
    )
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    for (user_id, currency) in users {
        let currency = currency.unwrap_or_else(|| "INR".to_string());
        if let Err(e) = write_snapshot(db, &user_id, &currency, today, now_iso).await {
            println!("{}", serde_json::json!({ "job": "net_worth_snapshot", "user": user_id, "error": e.to_string() }));
        }
    }
    Ok(())
}

// Handler wrappers
pub async fn sync_cleaner_handler(env: &worker::Env, _now: std::time::SystemTime) -> AppResult<()> {
    let db = crate::db::DbPool::new(env.d1("DB").map_err(|e| AppError::Internal(e.to_string()))?);
    let now_iso = now_iso();
    sync_cleaner(&db, &now_iso).await
}

pub async fn cleanup_statement_imports_handler(env: &worker::Env, _now: std::time::SystemTime) -> AppResult<()> {
    let db = crate::db::DbPool::new(env.d1("DB").map_err(|e| AppError::Internal(e.to_string()))?);
    let now_iso = now_iso();
    cleanup_statement_imports(&db, &now_iso).await
}

pub async fn purge_expired_sessions_handler(env: &worker::Env, _now: std::time::SystemTime) -> AppResult<()> {
    let db = crate::db::DbPool::new(env.d1("DB").map_err(|e| AppError::Internal(e.to_string()))?);
    let now_iso = now_iso();
    purge_expired_sessions(&db, &now_iso).await
}

pub async fn purge_dead_letters_handler(env: &worker::Env, _now: std::time::SystemTime) -> AppResult<()> {
    let db = crate::db::DbPool::new(env.d1("DB").map_err(|e| AppError::Internal(e.to_string()))?);
    purge_dead_letters(&db, chrono::Utc::now()).await
}

pub async fn check_deletions_handler(env: &worker::Env, _now: std::time::SystemTime) -> AppResult<()> {
    let db = crate::db::DbPool::new(env.d1("DB").map_err(|e| AppError::Internal(e.to_string()))?);
    let now_iso = now_iso();
    check_deletions(&db, env, &now_iso).await
}

pub async fn net_worth_snapshot_handler(env: &worker::Env, _now: std::time::SystemTime) -> AppResult<()> {
    let db = crate::db::DbPool::new(env.d1("DB").map_err(|e| AppError::Internal(e.to_string()))?);
    let now_iso = now_iso();
    net_worth_snapshot(&db, &now_iso).await
}

pub async fn expense_reminder_check_handler(env: &worker::Env, _now: std::time::SystemTime) -> AppResult<()> {
    let db = crate::db::DbPool::new(env.d1("DB").map_err(|e| AppError::Internal(e.to_string()))?);
    let now_iso = now_iso();
    crate::routes::comms::expense_reminder_check(&db, env, &now_iso).await
}