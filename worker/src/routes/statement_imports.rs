//! StatementImports routes — bank statement import with queue and confirm.
//! Ported from worker/src/api/statement_imports.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::random_uuid;
use crate::util::{now_iso, CURRENCY_CODES};
use crate::jobs::queue::enqueue;
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};
use chrono::Datelike;

#[derive(Deserialize, Serialize, Clone)]
struct ParsedRow {
    transaction_date: String,
    description: String,
    amount: f64,
    transaction_type: Option<String>,
    category: Option<String>,
    confidence: Option<f64>,
    merchant: Option<String>,
}

fn is_valid_row(row: &ParsedRow) -> bool {
    let date_ok = chrono::NaiveDate::parse_from_str(&row.transaction_date, "%Y-%m-%d").is_ok();
    let amount_ok = row.amount != 0.0 && row.amount.is_finite();
    let desc_ok = !row.description.trim().is_empty();
    date_ok && amount_ok && desc_ok
}

#[derive(Deserialize)]
struct CreateStatementImportBody {
    bank: Option<String>,
    file_digest: Option<String>,
    file_size: Option<u64>,
    transactions: Option<Vec<ParsedRow>>,
    trust: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct ConfirmBody {
    selected: Option<Vec<usize>>,
}

#[derive(sqlx::FromRow)]
struct StatementImportRow {
    id: String,
    status: String,
    result: Option<String>,
    error: Option<String>,
    confirmed_count: Option<i64>,
}

pub async fn statement_imports_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;
    let env = ctx.env;

    let body: CreateStatementImportBody = req.json().await?;

    let file_digest = body.file_digest.as_deref().unwrap_or("");
    if !regex::Regex::new(r"^[a-f0-9]{64}$").unwrap().is_match(file_digest) {
        return Err(AppError::ValidationFailed(vec!["invalid file digest".into()]));
    }

    let file_size = body.file_size.unwrap_or(0);
    if file_size == 0 || file_size > 10 * 1024 * 1024 {
        return Err(AppError::ValidationFailed(vec!["file must be under 10 MB".into()]));
    }

    let rows = body.transactions.unwrap_or_default();
    if rows.is_empty() || rows.len() > 2000 || !rows.iter().all(is_valid_row) {
        return Err(AppError::ValidationFailed(vec!["no valid transactions found in statement".into()]));
    }

    // Check for existing import with same file_digest
    let existing: Option<StatementImportRow> = query_as::<_, StatementImportRow>(
        "SELECT id, status, result, error FROM statement_imports WHERE user_id = ? AND file_digest = ?"
    )
    .bind(user_id)
    .bind(file_digest)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    if let Some(existing) = existing {
        let result: Option<serde_json::Value> = existing.result.as_ref().and_then(|s| serde_json::from_str(s).ok());
        return Ok(Response::from_json(&serde_json::json!({
            "id": existing.id,
            "status": existing.status,
            "result": result,
            "error": existing.error,
        }))?);
    }

    let id = random_uuid();
    let now = now_iso();
    let result_json = serde_json::json!({
        "transactions": rows,
        "trust": body.trust
    });
    let result_str = serde_json::to_string(&result_json).map_err(AppError::Serialization)?;

    query(
        "INSERT INTO statement_imports (id, user_id, status, bank, file_digest, file_size, result, created_at, updated_at)
         VALUES (?, ?, 'queued', ?, ?, ?, ?, ?, ?)"
    )
    .bind(&id)
    .bind(user_id)
    .bind(body.bank.as_deref().unwrap_or("unknown"))
    .bind(file_digest)
    .bind(file_size as i64)
    .bind(&result_str)
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    enqueue(&env, "import_statement", serde_json::json!({ "import_id": id })).await?;

    Ok(Response::from_json(&serde_json::json!({
        "id": id,
        "status": "queued",
    }))?)
}

pub async fn statement_imports_show(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let row: Option<StatementImportRow> = query_as::<_, StatementImportRow>(
        "SELECT id, status, result, error, confirmed_count FROM statement_imports WHERE id = ? AND user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(row) = row else { return Err(AppError::NotFound("Import not found".into())); };

    let result: Option<serde_json::Value> = row.result.as_ref().and_then(|s| serde_json::from_str(s).ok());
    let error: Option<serde_json::Value> = row.error.as_ref().and_then(|s| serde_json::from_str(s).ok());

    Ok(Response::from_json(&serde_json::json!({
        "id": row.id,
        "status": row.status,
        "confirmed_count": row.confirmed_count.unwrap_or(0),
        "result": result,
        "error": error,
    }))?)
}

pub async fn statement_imports_confirm(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let row: Option<StatementImportRow> = query_as::<_, StatementImportRow>(
        "SELECT id, status, result FROM statement_imports WHERE id = ? AND user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(row) = row else { return Err(AppError::NotFound("Import not found".into())); };

    if row.status != "done" {
        return Err(AppError::ValidationFailed(vec!["Import is not ready".into()]));
    }

    let body: ConfirmBody = req.json().await?;
    let indices = body.selected.unwrap_or_default();

    let result_val: serde_json::Value = row.result.as_ref().and_then(|s| serde_json::from_str(s).ok()).unwrap_or(serde_json::json!({ "transactions": [] }));
    let transactions_vec = result_val.get("transactions").and_then(|v| v.as_array()).unwrap_or(&Vec::new()).clone();
    let transactions = &transactions_vec;

    let mut imported = 0;
    let now = now_iso();

    for i in indices {
        if i >= transactions.len() { continue; }
        let txn_val = &transactions[i];
        let parsed: Option<ParsedRow> = serde_json::from_value(txn_val.clone()).ok();
        let Some(txn) = parsed else { continue; };
        if !is_valid_row(&txn) { continue; }

        let tx_type = txn.transaction_type.as_deref().unwrap_or("expense");
        let tx_type = if tx_type == "income" { "income" } else { "expense" };

        query(
            "INSERT INTO transactions (id, description, amount, transaction_type, transaction_date, currency_code, merchant, notes, user_id, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, 'INR', ?, ?, ?, ?, ?)"
        )
        .bind(random_uuid())
        .bind(txn.description.trim())
        .bind(txn.amount)
        .bind(tx_type)
        .bind(&txn.transaction_date)
        .bind(txn.merchant.as_deref().filter(|s| !s.is_empty()))
        .bind(txn.category.as_deref().filter(|s| !s.is_empty()))
        .bind(&user.id)
        .bind(&now)
        .bind(&now)
        .execute(db)
        .await
        .map_err(AppError::Database)?;

        imported += 1;
    }

    query(
        "UPDATE statement_imports SET confirmed_at = ?, confirmed_count = ?, updated_at = ? WHERE id = ?"
    )
    .bind(&now)
    .bind(imported)
    .bind(&now)
    .bind(&id)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    Ok(Response::from_json(&serde_json::json!({ "imported": imported }))?)
}