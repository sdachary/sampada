//! RecurringExpenses routes — index, calendar, show, create, update, destroy.
//! Ported from worker/src/api/recurring_expenses.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::random_uuid;
use crate::util::{now_iso, today_iso, symbol_for, bool_flag, CURRENCY_CODES};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};
use chrono::Datelike;

const FREQUENCIES: &[&str] = &["daily", "weekly", "monthly", "quarterly", "yearly"];

fn monthly_amount(amount: f64, frequency: &str) -> f64 {
    match frequency {
        "weekly" => amount * 4.33,
        "monthly" | "daily" => amount,
        "quarterly" => amount / 3.0,
        "yearly" => amount / 12.0,
        _ => amount,
    }
}

#[derive(Serialize)]
pub struct RecurringExpenseResponse {
    pub id: String,
    pub name: String,
    pub amount: f64,
    pub frequency: String,
    pub next_due_date: Option<String>,
    pub next_due_days: Option<i64>,
    pub monthly_amount: f64,
    pub category: Option<String>,
    pub auto_debit: bool,
    pub active: bool,
    pub notes: Option<String>,
    pub created_at: String,
    pub currency_code: String,
    pub currency_symbol: &'static str,
}

#[derive(Deserialize, Default)]
struct CreateRecurringExpenseBody {
    name: Option<String>,
    amount: Option<serde_json::Value>,
    frequency: Option<String>,
    next_due_date: Option<String>,
    category: Option<String>,
    auto_debit: Option<serde_json::Value>,
    active: Option<serde_json::Value>,
    notes: Option<String>,
    currency_code: Option<String>,
}

#[derive(Deserialize, Default)]
struct UpdateRecurringExpenseBody {
    name: Option<serde_json::Value>,
    amount: Option<serde_json::Value>,
    frequency: Option<serde_json::Value>,
    next_due_date: Option<serde_json::Value>,
    category: Option<serde_json::Value>,
    auto_debit: Option<serde_json::Value>,
    active: Option<serde_json::Value>,
    notes: Option<serde_json::Value>,
    currency_code: Option<serde_json::Value>,
}

#[derive(sqlx::FromRow)]
struct RecurringExpenseRow {
    id: String,
    name: String,
    amount: Option<f64>,
    frequency: String,
    next_due_date: Option<String>,
    category: Option<String>,
    auto_debit: Option<i64>,
    active: Option<i64>,
    notes: Option<String>,
    created_at: String,
    currency_code: String,
}

fn expense_json(row: RecurringExpenseRow) -> RecurringExpenseResponse {
    let amount = row.amount.unwrap_or(0.0);
    let cc = row.currency_code.clone();
    let next_due_days = row.next_due_date.as_ref().map(|ndd| {
        let today = today_iso();
        let ndd_date = chrono::NaiveDate::parse_from_str(ndd, "%Y-%m-%d").ok();
        let today_date = chrono::NaiveDate::parse_from_str(&today, "%Y-%m-%d").ok();
        ndd_date.zip(today_date).map(|(ndd, today)| (ndd - today).num_days())
    }).flatten();

    let frequency = row.frequency.clone();
    RecurringExpenseResponse {
        id: row.id,
        name: row.name,
        amount,
        frequency: frequency.clone(),
        next_due_date: row.next_due_date,
        next_due_days,
        monthly_amount: monthly_amount(amount, &frequency),
        category: row.category,
        auto_debit: bool_flag(row.auto_debit),
        active: bool_flag(row.active),
        notes: row.notes,
        created_at: row.created_at,
        currency_code: cc.clone(),
        currency_symbol: symbol_for(Some(&cc)),
    }
}

fn validate_recurring_expense(
    name: Option<&str>,
    amount: Option<f64>,
    frequency: Option<&str>,
) -> Vec<String> {
    let mut errs = Vec::new();
    let name = name.unwrap_or("").trim();
    if name.is_empty() {
        errs.push("Name can't be blank".into());
    }
    if amount.is_none() {
        errs.push("Amount can't be blank".into());
    }
    let frequency = frequency.unwrap_or("");
    if frequency.is_empty() {
        errs.push("Frequency can't be blank".into());
    } else if !FREQUENCIES.contains(&frequency) {
        errs.push("Frequency is not included in the list".into());
    }
    if let Some(amt) = amount {
        if amt <= 0.0 {
            errs.push("Amount must be greater than 0".into());
        }
    }
    errs
}

pub async fn recurring_expenses_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let rows: Vec<RecurringExpenseRow> = query_as::<_, RecurringExpenseRow>(
        "SELECT * FROM recurring_expenses WHERE user_id = ? ORDER BY created_at DESC"
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let expenses: Vec<RecurringExpenseResponse> = rows.into_iter().map(expense_json).collect();
    Ok(Response::from_json(&expenses)?)
}

pub async fn recurring_expenses_calendar(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let rows: Vec<RecurringExpenseRow> = query_as::<_, RecurringExpenseRow>(
        "SELECT * FROM recurring_expenses WHERE user_id = ? ORDER BY created_at DESC"
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let expenses: Vec<RecurringExpenseResponse> = rows.into_iter().map(expense_json).collect();
    Ok(Response::from_json(&serde_json::json!({ "expenses": expenses }))?)
}

pub async fn recurring_expenses_show(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let row: Option<RecurringExpenseRow> = query_as::<_, RecurringExpenseRow>(
        "SELECT * FROM recurring_expenses WHERE id = ? AND user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(row) = row else { return Err(AppError::NotFound("Record not found".into())); };
    Ok(Response::from_json(&expense_json(row))?)
}

pub async fn recurring_expenses_calendar_show(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let row: Option<RecurringExpenseRow> = query_as::<_, RecurringExpenseRow>(
        "SELECT * FROM recurring_expenses WHERE id = ? AND user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(row) = row else { return Err(AppError::NotFound("Record not found".into())); };
    Ok(Response::from_json(&serde_json::json!({ "expenses": [expense_json(row)] }))?)
}

pub async fn recurring_expenses_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let source = body.get("recurring_expense").cloned().unwrap_or(body);

    let name = source.get("name").and_then(|v| v.as_str()).map(|s| s.trim()).filter(|s| !s.is_empty());
    let amount = source.get("amount").and_then(|v| v.as_f64());
    let frequency = source.get("frequency").and_then(|v| v.as_str());

    let errs = validate_recurring_expense(name, amount, frequency);
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let now = now_iso();
    let id = random_uuid();

    query(
        "INSERT INTO recurring_expenses (id, user_id, name, amount, frequency, next_due_date, category, auto_debit, active, notes, currency_code, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
    )
    .bind(&id)
    .bind(user_id)
    .bind(name.unwrap())
    .bind(amount.unwrap())
    .bind(frequency.unwrap())
    .bind(source.get("next_due_date").and_then(|v| v.as_str()).filter(|s| !s.is_empty()))
    .bind(source.get("category").and_then(|v| v.as_str()).filter(|s| !s.is_empty()))
    .bind(if source.get("auto_debit").and_then(|v| v.as_bool()).unwrap_or(false) { 1 } else { 0 })
    .bind(if source.get("active").and_then(|v| v.as_bool()).unwrap_or(true) { 1 } else { 0 })
    .bind(source.get("notes").and_then(|v| v.as_str()).filter(|s| !s.is_empty()))
    .bind(source.get("currency_code").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or("INR"))
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    let row: Option<RecurringExpenseRow> = query_as::<_, RecurringExpenseRow>("SELECT * FROM recurring_expenses WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&expense_json(row.unwrap()))?.with_status(201))
}

pub async fn recurring_expenses_update(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let existing: Option<RecurringExpenseRow> = query_as::<_, RecurringExpenseRow>(
        "SELECT * FROM recurring_expenses WHERE id = ? AND user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(existing) = existing else { return Err(AppError::NotFound("Record not found".into())); };

    let body: serde_json::Value = req.json().await?;
    let source = body.get("recurring_expense").cloned().unwrap_or(body);

    let has = |k: &str| source.get(k).is_some();

    let name = if has("name") {
        source.get("name").and_then(|v| v.as_str()).map(|s| s.trim()).filter(|s| !s.is_empty())
    } else { Some(existing.name.as_str()) };
    let amount = if has("amount") { source.get("amount").and_then(|v| v.as_f64()) } else { existing.amount };
    let frequency = if has("frequency") {
        source.get("frequency").and_then(|v| v.as_str())
    } else { Some(existing.frequency.as_str()) };
    let next_due_date = if has("next_due_date") {
        source.get("next_due_date").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
    } else { existing.next_due_date.as_deref() };
    let category = if has("category") {
        source.get("category").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
    } else { existing.category.as_deref() };
    let auto_debit = if has("auto_debit") {
        Some(if source.get("auto_debit").and_then(|v| v.as_bool()).unwrap_or(false) { 1 } else { 0 })
    } else { existing.auto_debit };
    let active = if has("active") {
        Some(if source.get("active").and_then(|v| v.as_bool()).unwrap_or(false) { 1 } else { 0 })
    } else { existing.active };
    let notes = if has("notes") {
        source.get("notes").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
    } else { existing.notes.as_deref() };
    let currency_code = if has("currency_code") {
        source.get("currency_code").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|s| s.to_string())
    } else { Some(existing.currency_code.clone()) };

    let errs = validate_recurring_expense(name, amount, frequency);
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let mut sets = Vec::new();
    let mut values: Vec<String> = Vec::new();

    if has("name") { sets.push("name = ?"); values.push(name.unwrap().to_string()); }
    if has("amount") { sets.push("amount = ?"); values.push(amount.unwrap().to_string()); }
    if has("frequency") { sets.push("frequency = ?"); values.push(frequency.unwrap().to_string()); }
    if has("next_due_date") { sets.push("next_due_date = ?"); values.push(next_due_date.unwrap().to_string()); }
    if has("category") { sets.push("category = ?"); values.push(category.unwrap().to_string()); }
    if has("auto_debit") { sets.push("auto_debit = ?"); values.push(auto_debit.unwrap().to_string()); }
    if has("active") { sets.push("active = ?"); values.push(active.unwrap().to_string()); }
    if has("notes") { sets.push("notes = ?"); values.push(notes.unwrap().to_string()); }
    if has("currency_code") { sets.push("currency_code = ?"); values.push(currency_code.unwrap().to_string()); }

    if !sets.is_empty() {
        sets.push("updated_at = ?");
        values.push(now_iso());

        let sql = format!("UPDATE recurring_expenses SET {} WHERE id = ?", sets.join(", "));
        let mut q = query(&sql);
        for v in &values {
            q = q.bind(v);
        }
        q = q.bind(&id);
        q.execute(db).await.map_err(AppError::Database)?;
    }

    let row: Option<RecurringExpenseRow> = query_as::<_, RecurringExpenseRow>("SELECT * FROM recurring_expenses WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&expense_json(row.unwrap()))?)
}

pub async fn recurring_expenses_delete(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let result = query("DELETE FROM recurring_expenses WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.id)
        .execute(db)
        .await
        .map_err(AppError::Database)?;

    if result.rows_affected == 0 {
        return Err(AppError::NotFound("Record not found".into()));
    }
    let response = Response::empty()?.with_status(204);
    Ok(response)
}