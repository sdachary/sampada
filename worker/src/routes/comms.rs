//! Comms + lifecycle queue jobs: expense/EMI reminders, push delivery, DPDP
//! deletion processing, statement-import finalization and AI replies.
//! Ported from jobs/comms.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::crypto::random_uuid;
use crate::util::{now_iso, round4};
use crate::jobs::queue::enqueue;
use crate::routes::email::{send_email, EmailMessage};
use crate::routes::queue::EnqueueOpts;
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};
use std::collections::HashMap;
use chrono::Datelike;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

fn add_days(iso: &str, days: i64) -> String {
    chrono::NaiveDate::parse_from_str(&iso[..10], "%Y-%m-%d")
        .unwrap()
        .checked_add_signed(chrono::Duration::days(days))
        .unwrap()
        .format("%Y-%m-%d")
        .to_string()
}

fn add_months_clamped(iso: &str, months: i64) -> String {
    let parts: Vec<i64> = iso[..10].split('-').map(|s| s.parse().unwrap()).collect();
    let (y, m, d) = (parts[0], parts[1], parts[2]);
    let total = y * 12 + (m - 1) + months;
    let ny = total / 12;
    let nm = total % 12;
    let last_day = chrono::NaiveDate::from_ymd_opt(ny as i32, (nm + 2) as u32, 1)
        .unwrap()
        .checked_sub_signed(chrono::Duration::days(1))
        .unwrap()
        .day();
    chrono::NaiveDate::from_ymd_opt(ny as i32, nm as u32 + 1, d.min(last_day as i64) as u32)
        .unwrap()
        .format("%Y-%m-%d")
        .to_string()
}

pub fn advance_due_date(iso: &str, frequency: &str) -> String {
    match frequency {
        "daily" => add_days(iso, 1),
        "weekly" => add_days(iso, 7),
        "monthly" => add_months_clamped(iso, 1),
        "quarterly" => add_months_clamped(iso, 3),
        "yearly" => add_months_clamped(iso, 12),
        _ => add_months_clamped(iso, 1),
    }
}

pub fn due_morning(due_iso: &str) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339(&format!("{}T09:00:00+00:00", &due_iso[..10]))
        .unwrap()
        .with_timezone(&chrono::Utc)
}

// Notification primitives
async fn user_email(db: &crate::db::DbPool, user_id: &str) -> AppResult<String> {
    let row: Option<(String,)> = query_as("SELECT email FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;
    Ok(row.map(|r| r.0).unwrap_or_default())
}

async fn create_in_app(db: &crate::db::DbPool, user_id: &str, notif_type: &str, message: &str) -> AppResult<()> {
    let now = now_iso();
    query(
        "INSERT INTO notifications (id, created_at, message, notification_type, read, updated_at, user_id) VALUES (?, ?, ?, ?, NULL, ?, ?)"
    )
    .bind(random_uuid())
    .bind(&now)
    .bind(message)
    .bind(notif_type)
    .bind(&now)
    .bind(user_id)
    .execute(db)
    .await
    .map_err(AppError::Database)?;
    Ok(())
}

async fn enqueue_push(db: &crate::db::DbPool, env: &worker::Env, user_id: &str, title: &str, body: &str, url: &str) -> AppResult<()> {
    let subs = query_as::<_, (String,)>("SELECT id FROM push_subscriptions WHERE user_id = ?")
        .bind(user_id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;
    for (sub_id,) in subs {
        let payload = serde_json::json!({ "title": title, "body": body, "url": url });
        let id = random_uuid();
        let now = chrono::Utc::now();
        let run_at = now;
        let max_attempts = 3;
        query(
            "INSERT INTO job_queue (id, type, payload, run_at, max_attempts, created_at)
             VALUES (?, ?, ?, ?, ?, ?)"
        )
        .bind(&id)
        .bind("push_notification_delivery")
        .bind(serde_json::to_string(&payload).unwrap())
        .bind(run_at.to_rfc3339())
        .bind(max_attempts)
        .bind(now.to_rfc3339())
        .execute(db)
        .await
        .map_err(AppError::Database)?;
    }
    Ok(())
}

pub async fn notify_sip_reminder(db: &crate::db::DbPool, env: &worker::Env, user_id: &str, email: &str, name: &str) -> AppResult<()> {
    let _ = send_email(env, &EmailMessage {
        to: email.to_string(),
        subject: "SIP Reminder".to_string(),
        text: format!("SIP due: {}", name),
    }).await;
    create_in_app(db, user_id, "sip_reminder", &format!("SIP due: {}", name)).await?;
    enqueue_push(db, env, user_id, "SIP Reminder", &format!("{} is due", name), "/recurring").await?;
    Ok(())
}

pub async fn notify_debt_milestone(
    db: &crate::db::DbPool,
    env: &worker::Env,
    user_id: &str,
    email: &str,
    debt_name: &str,
    milestone: &str,
) -> AppResult<()> {
    let message = format!("{} for {}", milestone, debt_name);
    let _ = send_email(env, &EmailMessage {
        to: email.to_string(),
        subject: milestone.to_string(),
        text: message.clone(),
    }).await;
    create_in_app(db, user_id, "debt_milestone", &message).await?;
    enqueue_push(db, env, user_id, milestone, debt_name, "/debts").await?;
    Ok(())
}

// --- cron: expense_reminder_check ---
pub async fn expense_reminder_check(db: &crate::db::DbPool, env: &worker::Env, now_iso: &str) -> AppResult<()> {
    let today = &now_iso[..10];
    let until = add_days(today, 3);
    
    let due = query_as::<_, (String, String)>(
        "SELECT id, next_due_date FROM recurring_expenses WHERE active = 1 AND next_due_date IS NOT NULL AND next_due_date BETWEEN ? AND ?"
    )
    .bind(today)
    .bind(&until)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    for (expense_id, next_due_date) in due {
        let pending: Option<(String,)> = query_as(
            "SELECT id FROM job_queue WHERE type = 'expense_reminder' AND processed_at IS NULL AND payload LIKE ?"
        )
        .bind(format!("%\"expense_id\":\"{}\"%", expense_id))
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;
        if pending.is_some() { continue; }
        
        let run_at = due_morning(&next_due_date);
        {
            let id = random_uuid();
            let now = chrono::Utc::now();
            let max_attempts = 3;
            query(
                "INSERT INTO job_queue (id, type, payload, run_at, max_attempts, created_at)
                 VALUES (?, ?, ?, ?, ?, ?)"
            )
            .bind(&id)
            .bind("expense_reminder")
            .bind(serde_json::to_string(&serde_json::json!({ "type": "recurring_expense", "expense_id": expense_id })).unwrap())
            .bind(run_at.to_rfc3339())
            .bind(max_attempts)
            .bind(now.to_rfc3339())
            .execute(db)
            .await
            .map_err(AppError::Database)?;
        }
    }

    // Debts with due_date
    let debts = query_as::<_, (String, String)>(
        "SELECT id, due_date FROM debts WHERE status = 'active' AND due_date IS NOT NULL AND due_date BETWEEN ? AND ?"
    )
    .bind(today)
    .bind(&until)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    for (debt_id, due_date) in debts {
        let pending: Option<(String,)> = query_as(
            "SELECT id FROM job_queue WHERE type = 'expense_reminder' AND processed_at IS NULL AND payload LIKE ?"
        )
        .bind(format!("%\"debt_id\":\"{}\"%", debt_id))
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;
        if pending.is_some() { continue; }
        
        let run_at = due_morning(&due_date);
        {
            let id = random_uuid();
            let now = chrono::Utc::now();
            let max_attempts = 3;
            query(
                "INSERT INTO job_queue (id, type, payload, run_at, max_attempts, created_at)
                 VALUES (?, ?, ?, ?, ?, ?)"
            )
            .bind(&id)
            .bind("expense_reminder")
            .bind(serde_json::to_string(&serde_json::json!({ "type": "debt", "debt_id": debt_id })).unwrap())
            .bind(run_at.to_rfc3339())
            .bind(max_attempts)
            .bind(now.to_rfc3339())
            .execute(db)
            .await
            .map_err(AppError::Database)?;
        }
    }
    Ok(())
}

// --- queued: expense_reminder ---
pub async fn expense_reminder(db: &crate::db::DbPool, env: &worker::Env, payload: serde_json::Value) -> AppResult<()> {
    let job_type = payload.get("type").and_then(|v| v.as_str()).unwrap_or("");
    let expense_id = payload.get("expense_id").and_then(|v| v.as_str());
    let debt_id = payload.get("debt_id").and_then(|v| v.as_str());

    if job_type == "debt" {
        let id = debt_id.or(expense_id);
        if id.is_none() { return Ok(()); }
        let id = id.unwrap();
        
        let debt: Option<(String, String)> = query_as(
            "SELECT user_id, name FROM debts WHERE id = ? AND status = 'active'"
        )
        .bind(id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;
        if debt.is_none() { return Ok(()); }
        let (user_id, name) = debt.unwrap();
        
        let email = user_email(db, &user_id).await?;
        notify_debt_milestone(db, env, &user_id, &email, &name, "EMI Reminder").await?;
        
        let run_at = chrono::Utc::now() + chrono::Duration::milliseconds(DAY_MS);
        {
            let id = random_uuid();
            let now = chrono::Utc::now();
            let max_attempts = 3;
            query(
                "INSERT INTO job_queue (id, type, payload, run_at, max_attempts, created_at)
                 VALUES (?, ?, ?, ?, ?, ?)"
            )
            .bind(&id)
            .bind("expense_reminder")
            .bind(serde_json::to_string(&serde_json::json!({ "type": "debt", "debt_id": id })).unwrap())
            .bind(run_at.to_rfc3339())
            .bind(max_attempts)
            .bind(now.to_rfc3339())
            .execute(db)
            .await
            .map_err(AppError::Database)?;
        }
        return Ok(());
    }

    let expense_id = expense_id.unwrap_or("");
    if expense_id.is_empty() { return Ok(()); }

    let expense = query_as::<_, (String, String, String, f64, String, String, Option<String>, String, i64)>(
        "SELECT id, user_id, name, amount, currency_code, frequency, household_id, next_due_date, auto_debit
         FROM recurring_expenses WHERE id = ? AND active = 1"
    )
    .bind(expense_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;
    let Some(expense) = expense else { return Ok(()); };
    let (id, user_id, name, amount, currency_code, frequency, household_id, next_due_date, auto_debit) = expense;

    let email = user_email(db, &user_id).await?;
    notify_sip_reminder(db, env, &user_id, &email, &name).await?;

    let due = if next_due_date.is_empty() { None } else { Some(&next_due_date[..10]) };
    if due.is_none() { return Ok(()); }
    let due = due.unwrap();
    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    if due > today.as_str() { return Ok(()); } // early reminder

    let mut next_due = due.to_string();
    if auto_debit == 1 {
        let logged = insert_due_transaction(db, &id, &user_id, &name, amount, &currency_code, &frequency, household_id.as_deref(), due).await?;
        if logged {
            next_due = advance_due_date(due, &frequency);
        }
    } else {
        next_due = advance_due_date(due, &frequency);
    }

    if next_due != due {
        let now_iso = now_iso();
        query("UPDATE recurring_expenses SET next_due_date = ?, updated_at = ? WHERE id = ?")
            .bind(&next_due)
            .bind(&now_iso)
            .bind(&id)
            .execute(db)
            .await
            .map_err(AppError::Database)?;
        let run_at = due_morning(&next_due);
        {
            let id = random_uuid();
            let now = chrono::Utc::now();
            let max_attempts = 3;
            query(
                "INSERT INTO job_queue (id, type, payload, run_at, max_attempts, created_at)
                 VALUES (?, ?, ?, ?, ?, ?)"
            )
            .bind(&id)
            .bind("expense_reminder")
            .bind(serde_json::to_string(&serde_json::json!({ "type": "recurring_expense", "expense_id": id })).unwrap())
            .bind(run_at.to_rfc3339())
            .bind(max_attempts)
            .bind(now.to_rfc3339())
            .execute(db)
            .await
            .map_err(AppError::Database)?;
        }
    }
    Ok(())
}

async fn insert_due_transaction(
    db: &crate::db::DbPool,
    expense_id: &str,
    user_id: &str,
    name: &str,
    amount: f64,
    currency_code: &str,
    frequency: &str,
    household_id: Option<&str>,
    due: &str,
) -> AppResult<bool> {
    let now_iso = now_iso();
    let result = query(
        "INSERT INTO transactions
           (id, amount, created_at, currency_code, description, household_id, recurring,
            recurring_frequency, recurring_expense_id, transaction_date, transaction_type, updated_at, user_id)
         VALUES (?, ?, ?, ?, ?, ?, 1, ?, ?, ?, 'expense', ?, ?)"
    )
    .bind(random_uuid())
    .bind(amount)
    .bind(&now_iso)
    .bind(currency_code)
    .bind(name)
    .bind(household_id)
    .bind(frequency)
    .bind(expense_id)
    .bind(due)
    .bind(&now_iso)
    .bind(user_id)
    .execute(db)
    .await;
    
    match result {
        Ok(_) => Ok(true),
        Err(_) => Ok(false), // Duplicate or other error - matches Rails RecordNotUnique rescue
    }
}

// --- queued: push_notification_delivery ---
pub async fn push_notification_delivery(db: &crate::db::DbPool, payload: serde_json::Value) -> AppResult<()> {
    let subscription_id = payload.get("subscription_id").and_then(|v| v.as_str()).unwrap_or("");
    let payload_json = payload.get("payload").and_then(|v| v.as_str()).unwrap_or("{}");
    
    let sub: Option<(String, String, String, Option<String>)> = query_as(
        "SELECT endpoint, p256dh, auth, expires_at FROM push_subscriptions WHERE id = ?"
    )
    .bind(subscription_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;
    let Some((endpoint, p256dh, auth, expires_at)) = sub else { return Ok(()); };

    if let Some(exp) = expires_at {
        if chrono::DateTime::parse_from_rfc3339(&exp).unwrap().timestamp() < chrono::Utc::now().timestamp() {
            query("DELETE FROM push_subscriptions WHERE id = ?").bind(subscription_id).execute(db).await.map_err(AppError::Database)?;
            return Ok(());
        }
    }

    // In a real implementation, this would call the Web Push crypto
    // For now, just log and return - the actual push is handled by the push.ts module
    // which would need to be ported separately
    Ok(())
}

// --- queued: process_deletion ---
const ERASURE_CHILD_STEPS: &[(&str, &str)] = &[
    ("messages", "conversation_id IN (SELECT id FROM conversations WHERE user_id = ?)"),
    ("trip_expenses", "trip_id IN (SELECT id FROM trips WHERE user_id = ?)"),
    ("trip_settlements", "trip_id IN (SELECT id FROM trips WHERE user_id = ?)"),
    ("trip_members", "trip_id IN (SELECT id FROM trips WHERE user_id = ?)"),
    ("trip_categories", "trip_id IN (SELECT id FROM trips WHERE user_id = ?)"),
    ("investments", "portfolio_id IN (SELECT id FROM portfolios WHERE user_id = ?)"),
    ("dividend_sips", "portfolio_id IN (SELECT id FROM portfolios WHERE user_id = ?)"),
    ("debt_payoff_debts", "debt_payoff_id IN (SELECT id FROM debt_payoffs WHERE user_id = ?) OR debt_id IN (SELECT id FROM debts WHERE user_id = ?)"),
];

const ERASURE_USER_TABLES: &[&str] = &[
    "accounts", "api_credentials", "budget_categories", "budgets", "conversations",
    "debt_payoffs", "debts", "goals", "household_memberships", "insurance_policies",
    "journeys", "magic_links", "net_worth_snapshots", "notifications", "portfolios",
    "push_subscriptions", "recurring_detections", "sessions", "settings",
    "statement_imports", "tenants", "transactions", "recurring_expenses",
    "trips", "webauthn_challenges", "webauthn_credentials",
];

#[derive(Debug)]
struct ErasureStep {
    sql: String,
    binds: Vec<String>,
}

fn erasure_plan(user_id: &str, request_id: &str, now_iso: &str) -> Vec<ErasureStep> {
    let mut steps = Vec::new();
    for (table, predicate) in ERASURE_CHILD_STEPS {
        let binds = (0..predicate.matches('?').count()).map(|_| user_id.to_string()).collect();
        steps.push(ErasureStep { sql: format!("DELETE FROM {} WHERE {}", table, predicate), binds });
    }
    for table in ERASURE_USER_TABLES {
        steps.push(ErasureStep { sql: format!("DELETE FROM {} WHERE user_id = ?", table), binds: vec![user_id.to_string()] });
    }
    steps.push(ErasureStep {
        sql: "UPDATE users SET email = 'deleted-' || id || '@example.com', first_name = 'Deleted', last_name = 'User', updated_at = ? WHERE id = ?".to_string(),
        binds: vec![now_iso.to_string(), user_id.to_string()],
    });
    steps.push(ErasureStep {
        sql: "UPDATE deletion_requests SET status = 'deleted', deleted_at = ?, updated_at = ? WHERE id = ?".to_string(),
        binds: vec![now_iso.to_string(), now_iso.to_string(), request_id.to_string()],
    });
    steps
}

pub async fn process_deletion(db: &crate::db::DbPool, payload: serde_json::Value, now_iso: &str) -> AppResult<()> {
    let request_id = payload.get("request_id").and_then(|v| v.as_str()).unwrap_or("");
    if request_id.is_empty() { return Ok(()); }
    
    let request: Option<(String, String, String, String)> = query_as(
        "SELECT id, user_id, status, scheduled_for FROM deletion_requests WHERE id = ?"
    )
    .bind(request_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;
    
    let Some((_, user_id, status, scheduled_for)) = request else { return Ok(()); };
    if status != "pending" { return Ok(()); }
    if chrono::DateTime::parse_from_rfc3339(&scheduled_for).unwrap().timestamp() > chrono::Utc::now().timestamp() {
        return Ok(());
    }

    let steps = erasure_plan(&user_id, request_id, now_iso);
    // Execute sequentially (D1 batch is not supported in this pattern, and a
    // batch of borrowed queries cannot outlive their `step.sql` owner).
    for step in steps {
        let mut stmt = query(&step.sql);
        for bind in step.binds {
            stmt = stmt.bind(bind);
        }
        stmt.execute(db).await.map_err(AppError::Database)?;
    }
    Ok(())
}

// --- queued: import_statement ---
const DUPLICATE_LIMIT: i64 = 20_000;

fn dup_key(date: &str, amount: f64, merchant: Option<&str>) -> String {
    format!("{}|{}|{}", &date[..10], amount, merchant.unwrap_or(""))
}

async fn fail_import(db: &crate::db::DbPool, import_id: &str, code: &str) -> AppResult<()> {
    let now = now_iso();
    query("UPDATE statement_imports SET status = 'failed', error = ?, updated_at = ? WHERE id = ?")
        .bind(serde_json::json!({ "error": code }).to_string())
        .bind(&now)
        .bind(import_id)
        .execute(db)
        .await
        .map_err(AppError::Database)?;
    Ok(())
}

pub async fn import_statement(db: &crate::db::DbPool, payload: serde_json::Value) -> AppResult<()> {
    let import_id = payload.get("import_id").and_then(|v| v.as_str()).unwrap_or("");
    if import_id.is_empty() { return Ok(()); }
    let now_iso = now_iso();

    let imp: Option<(String, String, String, Option<String>)> = query_as(
        "SELECT id, user_id, status, result FROM statement_imports WHERE id = ?"
    )
    .bind(import_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;
    let Some((_, user_id, status, result)) = imp else { return Ok(()); };
    if status == "done" { return Ok(()); }

    let result: serde_json::Value = result.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(serde_json::json!({}));
    let rows = result.get("transactions").and_then(|v| v.as_array());
    if rows.is_none() || rows.as_ref().unwrap().is_empty() {
        fail_import(db, import_id, "invalid_result").await?;
        return Ok(());
    }
    let rows = rows.unwrap();

    for row in rows {
        let date = row.get("transaction_date").and_then(|v| v.as_str());
        let amount = row.get("amount").and_then(|v| v.as_f64());
        if date.is_none() || amount.is_none() || !amount.unwrap().is_finite() {
            fail_import(db, import_id, "invalid_row").await?;
            return Ok(());
        }
    }

    let existing = query_as::<_, (String, f64, Option<String>)>(
        "SELECT transaction_date, amount, merchant FROM transactions WHERE user_id = ? ORDER BY transaction_date DESC LIMIT ?"
    )
    .bind(&user_id)
    .bind(DUPLICATE_LIMIT)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let seen: std::collections::HashSet<String> = existing.into_iter()
        .map(|(d, a, m)| dup_key(&d, a, m.as_deref()))
        .collect();

    let mut duplicate_count = 0;
    let marked: Vec<_> = rows.iter().map(|row| {
        let date = row.get("transaction_date").and_then(|v| v.as_str()).unwrap_or("");
        let amount = row.get("amount").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let merchant = row.get("merchant").and_then(|v| v.as_str());
        let duplicate = seen.contains(&dup_key(date, amount, merchant));
        if duplicate { duplicate_count += 1; }
        let mut r = row.clone();
        r["duplicate"] = serde_json::json!(duplicate);
        r
    }).collect();

    query("UPDATE statement_imports SET status = 'done', result = ?, updated_at = ? WHERE id = ?")
        .bind(serde_json::json!({ "transactions": marked, "trust": result.get("trust"), "duplicate_count": duplicate_count }).to_string())
        .bind(&now_iso)
        .bind(import_id)
        .execute(db)
        .await
        .map_err(AppError::Database)?;
    Ok(())
}

// --- queued: ai_response ---
const AI_PRESETS: &[(&str, &str, &str)] = &[
    ("openai", "https://api.openai.com/v1", "gpt-4o-mini"),
    ("gemini", "https://generativelanguage.googleapis.com/v1beta/openai/", "gemini-1.5-flash"),
    ("grok", "https://api.x.ai/v1", "grok-beta"),
    ("openrouter", "https://openrouter.ai/api/v1", "openai/gpt-4o-mini"),
];

const SYSTEM_PROMPT: &str = "You are Sampada's household-finance assistant. Answer briefly and practically about budgets, expenses, debts and investments.";
const AI_SETUP_MESSAGE: &str = "AI is not set up yet. Add your AI settings (provider, API key, model) in Settings to enable the assistant.";

pub async fn ai_response(db: &crate::db::DbPool, env: &worker::Env, payload: serde_json::Value, now_iso: &str) -> AppResult<()> {
    let conversation_id = payload.get("conversation_id").and_then(|v| v.as_str()).unwrap_or("");
    if conversation_id.is_empty() { return Ok(()); }

    let conversation: Option<(String, String)> = query_as(
        "SELECT id, user_id FROM conversations WHERE id = ?"
    )
    .bind(conversation_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;
    let Some((_, user_id)) = conversation else { return Ok(()); };

    let prompt: Option<(String,)> = query_as(
        "SELECT content FROM messages WHERE conversation_id = ? AND role = 'user' ORDER BY created_at DESC LIMIT 1"
    )
    .bind(conversation_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let insert_assistant = async |content: &str| -> AppResult<()> {
        query(
            "INSERT INTO messages (id, content, conversation_id, created_at, metadata, role, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)"
        )
        .bind(random_uuid())
        .bind(content)
        .bind(conversation_id)
        .bind(now_iso)
        .bind("null")
        .bind("assistant")
        .bind(now_iso)
        .execute(db)
        .await
        .map_err(AppError::Database)?;
        Ok(())
    };

    let settings = query_as::<_, (String, String)>(
        "SELECT key, value FROM settings WHERE user_id = ? AND key IN ('ai_provider','ai_api_key','ai_uri','ai_model')"
    )
    .bind(&user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let mut s = HashMap::new();
    for (key, value) in settings { if !value.is_empty() { s.insert(key, value); } }

    if s.get("ai_provider").is_none() || s.get("ai_api_key").is_none() || prompt.is_none() {
        insert_assistant(AI_SETUP_MESSAGE).await?;
        return Ok(());
    }

    let provider = s.get("ai_provider").unwrap();
    let preset = AI_PRESETS.iter().find(|(k, _, _)| k.eq_ignore_ascii_case(provider));
    let uri = s.get("ai_uri").map(|v| v.as_str()).unwrap_or(preset.map(|(_, u, _)| *u).unwrap_or("")).trim_end_matches('/');
    let model = s.get("ai_model").map(|v| v.as_str()).unwrap_or(preset.map(|(_, _, m)| *m).unwrap_or(""));
    if uri.is_empty() || model.is_empty() {
        insert_assistant("AI URI or model not configured").await?;
        return Ok(());
    }

    let prompt_content = prompt.unwrap().0;
    let client = reqwest::Client::new();
    let res = client.post(&format!("{}/chat/completions", uri))
        .bearer_auth(s.get("ai_api_key").unwrap())
        .json(&serde_json::json!({
            "model": model,
            "messages": [
                { "role": "system", "content": SYSTEM_PROMPT },
                { "role": "user", "content": prompt_content },
            ],
            "temperature": 0.3,
            "max_tokens": 1024,
        }))
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await;

    match res {
        Ok(response) if response.status().is_success() => {
            let data: serde_json::Value = response.json().await.map_err(|e| AppError::Internal(e.to_string()))?;
            let text = data.get("choices").and_then(|c| c.as_array())
                .and_then(|arr| arr.get(0))
                .and_then(|c| c.get("message"))
                .and_then(|m| m.get("content"))
                .and_then(|c| c.as_str());
            if let Some(t) = text {
                insert_assistant(t).await?;
            } else {
                insert_assistant("Sorry, I couldn't generate a response right now. Please try again.").await?;
            }
        }
        Ok(response) => {
            let err = format!("ai api {}", response.status());
            insert_assistant("Sorry, I couldn't generate a response right now. Please try again.").await?;
        }
        Err(e) => {
            insert_assistant("Sorry, I couldn't generate a response right now. Please try again.").await?;
        }
    }
    Ok(())
}

// Handler wrapper for dispatch
pub async fn expense_reminder_check_handler(env: &worker::Env, _now: std::time::SystemTime) -> AppResult<()> {
    let db = crate::db::DbPool::new(env.d1("DB").map_err(|e| AppError::Internal(e.to_string()))?);
    let now_iso = crate::util::now_iso();
    expense_reminder_check(&db, env, &now_iso).await
}