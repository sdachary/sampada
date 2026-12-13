//! D1-backed queue for on-demand jobs (was Sidekiq + Redis).
//! Ported from jobs/queue.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::crypto::random_uuid;
use crate::routes::comms::{
    expense_reminder, push_notification_delivery, process_deletion, import_statement, ai_response,
};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};
use std::collections::HashMap;

/// Queue job types - matches the job_queue table type column
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum QueueJobType {
    ExpenseReminder,
    PushNotificationDelivery,
    ProcessDeletion,
    ImportStatement,
    AiResponse,
}

impl QueueJobType {
    pub fn as_str(&self) -> &'static str {
        match self {
            QueueJobType::ExpenseReminder => "expense_reminder",
            QueueJobType::PushNotificationDelivery => "push_notification_delivery",
            QueueJobType::ProcessDeletion => "process_deletion",
            QueueJobType::ImportStatement => "import_statement",
            QueueJobType::AiResponse => "ai_response",
        }
    }
}

impl std::str::FromStr for QueueJobType {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "expense_reminder" => Ok(QueueJobType::ExpenseReminder),
            "push_notification_delivery" => Ok(QueueJobType::PushNotificationDelivery),
            "process_deletion" => Ok(QueueJobType::ProcessDeletion),
            "import_statement" => Ok(QueueJobType::ImportStatement),
            "ai_response" => Ok(QueueJobType::AiResponse),
            _ => Err(()),
        }
    }
}

#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct EnqueueOpts {
    pub run_at: Option<chrono::DateTime<chrono::Utc>>,
    pub max_attempts: Option<i64>,
}

impl Default for EnqueueOpts {
    fn default() -> Self {
        EnqueueOpts { run_at: None, max_attempts: Some(3) }
    }
}

/// Enqueue a job to the job_queue table.
pub async fn enqueue(
    db: &crate::db::DbPool,
    job_type: &str,
    payload: &serde_json::Value,
    opts: EnqueueOpts,
) -> AppResult<String> {
    let id = random_uuid();
    let now = chrono::Utc::now();
    let run_at = opts.run_at.unwrap_or(now);
    let max_attempts = opts.max_attempts.unwrap_or(3);
    
    query(
        "INSERT INTO job_queue (id, type, payload, run_at, max_attempts, created_at)
         VALUES (?, ?, ?, ?, ?, ?)"
    )
    .bind(&id)
    .bind(job_type)
    .bind(serde_json::to_string(payload).unwrap())
    .bind(run_at.to_rfc3339())
    .bind(max_attempts)
    .bind(now.to_rfc3339())
    .execute(db)
    .await
    .map_err(AppError::Database)?;
    Ok(id)
}

/// Pure retry/dead-letter decision: what to do with a failed attempt.
pub fn outcome_for(attempts_after_run: i64, max_attempts: i64) -> (bool, bool) {
    if attempts_after_run >= max_attempts {
        (true, false) // dead, no retry
    } else {
        (false, true) // not dead, retry
    }
}

/// Claim + run every due queue row.
pub async fn drain_due(
    db: &crate::db::DbPool,
    env: &worker::Env,
    now: chrono::DateTime<chrono::Utc>,
    limit: i64,
) -> AppResult<(i64, i64)> {
    let now_iso = now.to_rfc3339();
    let due = query_as::<_, (String, String, String, i64, i64)>(
        "SELECT id, type, payload, attempts, max_attempts FROM job_queue
         WHERE processed_at IS NULL AND run_at <= ? LIMIT ?"
    )
    .bind(&now_iso)
    .bind(limit)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let mut processed = 0;
    let mut failed = 0;

    for (id, job_type, payload_str, attempts, max_attempts) in due {
        let attempts_after_run = attempts + 1;
        let payload: serde_json::Value = serde_json::from_str(&payload_str).unwrap_or(serde_json::json!({}));
        
        let result = match job_type.as_str() {
            "expense_reminder" => expense_reminder(db, env, payload).await,
            "push_notification_delivery" => push_notification_delivery(db, payload).await,
            "process_deletion" => process_deletion(db, payload, &now_iso).await,
            "import_statement" => import_statement(db, payload).await,
            "ai_response" => ai_response(db, env, payload, &now_iso).await,
            _ => Err(AppError::Internal(format!("no handler for type {}", job_type))),
        };

        match result {
            Ok(()) => {
                query("UPDATE job_queue SET attempts = ?, processed_at = ? WHERE id = ?")
                    .bind(attempts_after_run)
                    .bind(&now_iso)
                    .bind(&id)
                    .execute(db)
                    .await
                    .map_err(AppError::Database)?;
                processed += 1;
            }
            Err(e) => {
                let (dead, _retry) = outcome_for(attempts_after_run, max_attempts);
                query(
                    "UPDATE job_queue SET attempts = ?, last_error = ?, processed_at = ? WHERE id = ?"
                )
                .bind(attempts_after_run)
                .bind(e.to_string())
                .bind(if dead { Some(now_iso.clone()) } else { None })
                .bind(&id)
                .execute(db)
                .await
                .map_err(AppError::Database)?;
                failed += 1;
            }
        }
    }

    Ok((processed, failed))
}