//! Transactions routes — index, show, create, update, destroy, bulk_create, monthly_totals.
//! Ported from worker/src/api/transactions.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::{random_uuid, cast_decimal, cast_date, cast_boolean_like, ruby_to_i};
use crate::util::{num, round2, symbol_for, now_iso, parse_csv_line, CURRENCY_CODES};
use crate::vectors::{index_transactions, delete_vector, IndexableTxn};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};
use chrono::Datelike;
use std::collections::HashMap;

#[derive(Serialize)]
pub struct TransactionResponse {
    pub id: String,
    pub description: String,
    pub amount: f64,
    pub transaction_type: String,
    pub transaction_date: String,
    pub currency_code: String,
    pub currency_symbol: &'static str,
    pub budget_category_id: Option<String>,
    pub category_name: Option<String>,
    pub merchant: Option<String>,
    pub notes: Option<String>,
    pub recurring: bool,
    pub account_id: Option<String>,
    pub transfer_account_id: Option<String>,
    pub created_at: String,
}

#[derive(Serialize)]
pub struct PaginatedTransactionsResponse {
    pub transactions: Vec<TransactionResponse>,
    pub pagination: PaginationInfo,
}

#[derive(Serialize)]
pub struct PaginationInfo {
    pub total: i64,
    pub page: i64,
    pub per: i64,
}

#[derive(Serialize)]
pub struct MonthlyTotalEntry {
    pub month: String,
    pub label: String,
    pub expenses: f64,
    pub income: f64,
    pub net: f64,
}

#[derive(Serialize)]
pub struct BulkCreateResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dry_run: Option<bool>,
    pub imported: i64,
    pub errors: Vec<BulkError>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<Vec<serde_json::Value>>,
}

#[derive(Serialize)]
pub struct BulkError {
    pub row: i64,
    pub error: String,
}

#[derive(Deserialize, Default)]
struct CreateTransactionBody {
    description: Option<String>,
    amount: Option<serde_json::Value>,
    transaction_date: Option<String>,
    transaction_type: Option<String>,
    currency_code: Option<String>,
    budget_category_id: Option<String>,
    merchant: Option<String>,
    notes: Option<String>,
    recurring: Option<serde_json::Value>,
    recurring_frequency: Option<String>,
    household_id: Option<String>,
    account_id: Option<serde_json::Value>,
}

#[derive(Deserialize, Default)]
struct UpdateTransactionBody {
    description: Option<serde_json::Value>,
    amount: Option<serde_json::Value>,
    transaction_date: Option<serde_json::Value>,
    transaction_type: Option<serde_json::Value>,
    currency_code: Option<serde_json::Value>,
    budget_category_id: Option<serde_json::Value>,
    merchant: Option<serde_json::Value>,
    notes: Option<serde_json::Value>,
    recurring: Option<serde_json::Value>,
    recurring_frequency: Option<serde_json::Value>,
    household_id: Option<serde_json::Value>,
    account_id: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct BulkCreateBody {
    transactions_csv: Option<String>,
    csv: Option<String>,
    dry_run: Option<bool>,
}

#[derive(Deserialize, Default)]
struct MonthlyTotalsQuery {
    months: Option<String>,
}

#[derive(Deserialize, Default)]
struct IndexQuery {
    page: Option<String>,
    per: Option<String>,
    budget_category_id: Option<String>,
    transaction_type: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
    uncategorized: Option<String>,
}

#[derive(sqlx::FromRow)]
struct TxnRow {
    id: String,
    description: String,
    amount: Option<f64>,
    transaction_type: Option<String>,
    transaction_date: String,
    currency_code: Option<String>,
    budget_category_id: Option<String>,
    merchant: Option<String>,
    notes: Option<String>,
    recurring: Option<i64>,
    recurring_frequency: Option<String>,
    household_id: Option<String>,
    account_id: Option<String>,
    transfer_account_id: Option<String>,
    user_id: String,
    created_at: String,
    updated_at: String,
}

#[derive(sqlx::FromRow)]
struct CountRow {
    n: i64,
}

#[derive(sqlx::FromRow)]
struct AccountRow {
    id: String,
}

#[derive(sqlx::FromRow)]
struct MonthlyRow {
    m: String,
    expenses: Option<f64>,
    income: Option<f64>,
}

fn transaction_json(t: TxnRow) -> TransactionResponse {
    let cc = t.currency_code.as_deref().unwrap_or("INR");
    TransactionResponse {
        id: t.id,
        description: t.description,
        amount: num(t.amount),
        transaction_type: t.transaction_type.unwrap_or_default(),
        transaction_date: t.transaction_date,
        currency_code: cc.to_string(),
        currency_symbol: symbol_for(Some(cc)),
        budget_category_id: t.budget_category_id,
        category_name: None,
        merchant: t.merchant,
        notes: t.notes,
        recurring: t.recurring.unwrap_or(0) == 1,
        account_id: t.account_id,
        transfer_account_id: t.transfer_account_id,
        created_at: t.created_at,
    }
}

async fn resolve_account(
    db: &crate::db::DbPool,
    user_id: &str,
    account_id: Option<serde_json::Value>,
) -> AppResult<Option<String>> {
    let Some(acc_id) = account_id else { return Ok(None); };
    let id = match acc_id {
        serde_json::Value::String(s) => s,
        serde_json::Value::Null => return Ok(None),
        _ => return Err(AppError::ValidationFailed(vec!["Account not found".into()])),
    };
    let row: Option<AccountRow> = query_as::<_, AccountRow>(
        "SELECT id FROM accounts WHERE id = ? AND user_id = ? AND archived_at IS NULL"
    )
    .bind(&id)
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;
    Ok(row.map(|r| r.id))
}

fn validate_txn(
    description: Option<&str>,
    amount: Option<f64>,
    transaction_date: Option<&str>,
    transaction_type: Option<&str>,
    currency_code: Option<&str>,
) -> Vec<String> {
    let mut errs = Vec::new();
    if description.map_or(true, |s| s.trim().is_empty()) {
        errs.push("Description can't be blank".into());
    }
    if amount.is_none() {
        errs.push("Amount can't be blank".into());
    }
    if transaction_date.map_or(true, |s| s.trim().is_empty()) {
        errs.push("Transaction date can't be blank".into());
    }
    if let Some(amt) = amount {
        if amt == 0.0 {
            errs.push("Amount must be other than 0".into());
        }
    }
    if transaction_type.is_none() || !["expense", "income", "transfer"].contains(&transaction_type.unwrap()) {
        errs.push("Transaction type is not included in the list".into());
    }
    if let Some(cc) = currency_code {
        if !CURRENCY_CODES.contains(&cc) {
            errs.push("Currency code is not included in the list".into());
        }
    }
    errs
}

pub async fn transactions_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let query_params: IndexQuery = req.query().unwrap_or_default();
    let page = query_params.page.as_deref().and_then(|s| s.parse::<i64>().ok()).unwrap_or(1).max(1);
    let per = query_params.per.as_deref().and_then(|s| s.parse::<i64>().ok()).unwrap_or(50).max(1);

    let mut filters = vec!["user_id = ?".to_string()];
    let mut params: Vec<String> = vec![user_id.to_string()];

    if let Some(budget_category_id) = query_params.budget_category_id {
        filters.push("budget_category_id = ?".to_string());
        params.push(budget_category_id);
    }
    if let Some(transaction_type) = query_params.transaction_type {
        filters.push("transaction_type = ?".to_string());
        params.push(transaction_type);
    }
    if let Some(start_date) = query_params.start_date {
        filters.push("transaction_date >= ?".to_string());
        params.push(start_date);
    }
    if let Some(end_date) = query_params.end_date {
        filters.push("transaction_date <= ?".to_string());
        params.push(end_date);
    }
    if query_params.uncategorized.is_some() {
        filters.push("budget_category_id IS NULL".to_string());
    }

    let where_clause = format!("WHERE {}", filters.join(" AND "));

    // Total count - build query with all params at once
    let count_sql = format!("SELECT COUNT(*) AS n FROM transactions {}", where_clause);
    let mut count_query = query_as::<_, CountRow>(&count_sql);
    for p in &params {
        count_query = count_query.bind(p);
    }
    let total_row: Option<CountRow> = count_query.fetch_optional(db).await.map_err(AppError::Database)?;

    let total = total_row.map(|r| r.n).unwrap_or(0);
    let offset = (page - 1) * per;

    // Fetch rows - build query with all params at once
    let select_sql = format!(
        "SELECT * FROM transactions {} ORDER BY transaction_date IS NULL DESC, transaction_date DESC, created_at DESC LIMIT ? OFFSET ?",
        where_clause
    );
    let mut rows_query = query_as::<_, TxnRow>(&select_sql);
    for p in &params {
        rows_query = rows_query.bind(p);
    }
    rows_query = rows_query.bind(per).bind(offset);
    let rows: Vec<TxnRow> = rows_query.fetch_all(db).await.map_err(AppError::Database)?;

    let transactions: Vec<TransactionResponse> = rows.into_iter().map(transaction_json).collect();

    let response = PaginatedTransactionsResponse {
        transactions,
        pagination: PaginationInfo { total, page, per },
    };
    Ok(Response::from_json(&response)?)
}

pub async fn transactions_show(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let row: Option<TxnRow> = query_as::<_, TxnRow>("SELECT * FROM transactions WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    let Some(row) = row else { return Err(AppError::NotFound("Record not found".into())); };
    Ok(Response::from_json(&transaction_json(row))?)
}

pub async fn transactions_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let source = body.get("transaction").cloned().unwrap_or(body);
    let source: CreateTransactionBody = serde_json::from_value(source).unwrap_or_default();

    let description = source.description;
    let amount = cast_decimal(source.amount.clone());
    let transaction_date = cast_date(source.transaction_date.clone().map(serde_json::Value::String));
    let transaction_type = source.transaction_type.as_deref().map(|s| s.to_string()).or_else(|| Some("expense".into()));
    let currency_code = source.currency_code.as_deref().map(|s| s.to_string()).or_else(|| Some("INR".into()));

    let errs = validate_txn(
        description.as_deref(),
        amount,
        transaction_date.as_deref(),
        transaction_type.as_deref(),
        currency_code.as_deref(),
    );
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let account_id = resolve_account(db, user_id, source.account_id.clone()).await?;

    let now = now_iso();
    let id = random_uuid();
    let recurring = source.recurring.as_ref()
        .map(|v| cast_boolean_like(Some(v.clone())))
        .unwrap_or(false);

    query(
        "INSERT INTO transactions (id, description, amount, transaction_type, transaction_date,
         currency_code, budget_category_id, merchant, notes, recurring, recurring_frequency,
         household_id, account_id, user_id, created_at, updated_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
    )
    .bind(&id)
    .bind(&description)
    .bind(amount)
    .bind(&transaction_type)
    .bind(&transaction_date)
    .bind(&currency_code)
    .bind(source.budget_category_id.as_deref())
    .bind(source.merchant.as_deref())
    .bind(source.notes.as_deref())
    .bind(if recurring { 1 } else { 0 })
    .bind(source.recurring_frequency.as_deref())
    .bind(source.household_id.as_deref())
    .bind(account_id)
    .bind(user_id)
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    let row: Option<TxnRow> = query_as::<_, TxnRow>("SELECT * FROM transactions WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&transaction_json(row.unwrap()))?.with_status(201))
}

pub async fn transactions_update(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let existing: Option<TxnRow> = query_as::<_, TxnRow>("SELECT * FROM transactions WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    let Some(existing) = existing else { return Err(AppError::NotFound("Record not found".into())); };

    let body: serde_json::Value = req.json().await?;
    let source = body.get("transaction").cloned().unwrap_or(body);

    // Check if a field was provided in the request body
    let has = |k: &str| source.get(k).is_some();

    let description = if has("description") {
        source.get("description").and_then(|v| v.as_str()).map(|s| s.to_string())
    } else { Some(existing.description.clone()) };
    let amount = if has("amount") { cast_decimal(source.get("amount").cloned()) }
    else { existing.amount };
    let transaction_date = if has("transaction_date") { cast_date(source.get("transaction_date").cloned().map(|v| v.as_str().map(|s| s.to_string())).flatten().map(serde_json::Value::String)) }
    else { Some(existing.transaction_date.clone()) };
    let transaction_type = if has("transaction_type") {
        source.get("transaction_type").and_then(|v| v.as_str()).map(|s| s.to_string())
    } else { existing.transaction_type.clone() };
    let currency_code = if has("currency_code") {
        source.get("currency_code").and_then(|v| v.as_str()).map(|s| s.to_string())
    } else { existing.currency_code.clone() };

    let errs = validate_txn(
        description.as_deref(),
        amount,
        transaction_date.as_deref(),
        transaction_type.as_deref(),
        currency_code.as_deref(),
    );
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let mut sets = Vec::new();
    let mut values: Vec<String> = Vec::new();

    if has("description") { sets.push("description = ?"); values.push(description.unwrap()); }
    if has("amount") { sets.push("amount = ?"); values.push(amount.unwrap().to_string()); }
    if has("transaction_date") { sets.push("transaction_date = ?"); values.push(transaction_date.unwrap()); }
    if has("transaction_type") { sets.push("transaction_type = ?"); values.push(transaction_type.unwrap()); }
    if has("currency_code") { sets.push("currency_code = ?"); values.push(currency_code.unwrap()); }
    if has("budget_category_id") { 
        let v = source.get("budget_category_id").and_then(|v| v.as_str()).unwrap_or("");
        sets.push("budget_category_id = ?"); values.push(v.to_string()); 
    }
    if has("merchant") { 
        let v = source.get("merchant").and_then(|v| v.as_str()).unwrap_or("");
        sets.push("merchant = ?"); values.push(v.to_string()); 
    }
    if has("notes") { 
        let v = source.get("notes").and_then(|v| v.as_str()).unwrap_or("");
        sets.push("notes = ?"); values.push(v.to_string()); 
    }
    if has("recurring") { 
        let v = source.get("recurring").cloned();
        sets.push("recurring = ?"); values.push(if cast_boolean_like(v) { "1" } else { "0" }.to_string()); 
    }
    if has("recurring_frequency") { 
        let v = source.get("recurring_frequency").and_then(|v| v.as_str()).unwrap_or("");
        sets.push("recurring_frequency = ?"); values.push(v.to_string()); 
    }
    if has("household_id") { 
        let v = source.get("household_id").and_then(|v| v.as_str()).unwrap_or("");
        sets.push("household_id = ?"); values.push(v.to_string()); 
    }
    if has("account_id") {
        let account_id = resolve_account(db, &user.id, source.get("account_id").cloned()).await?;
        sets.push("account_id = ?");
        values.push(account_id.unwrap_or_default());
    }
    if sets.is_empty() {
        return Ok(Response::from_json(&transaction_json(existing))?);
    }

    sets.push("updated_at = ?");
    values.push(now_iso());

    let sql = format!("UPDATE transactions SET {} WHERE id = ?", sets.join(", "));
    let mut query_builder = query(&sql);
    for v in values {
        query_builder = query_builder.bind(v);
    }
    query_builder = query_builder.bind(&id);
    query_builder.execute(db).await.map_err(AppError::Database)?;

    let row: Option<TxnRow> = query_as::<_, TxnRow>("SELECT * FROM transactions WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&transaction_json(row.unwrap()))?)
}

pub async fn transactions_delete(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let result = query("DELETE FROM transactions WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.id)
        .execute(db)
        .await
        .map_err(AppError::Database)?;

    if result.rows_affected == 0 {
        return Err(AppError::NotFound("Record not found".into()));
    }
    delete_vector(db, &id).await?;
    let response = Response::empty()?.with_status(204);
    Ok(response)
}

pub async fn transactions_bulk_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: BulkCreateBody = req.json().await?;
    let csv_text = body.transactions_csv.or(body.csv);
    let dry_run = body.dry_run.unwrap_or(false);

    let csv_text = csv_text.ok_or_else(|| AppError::ValidationFailed(vec!["csv required".into()]))?;

    // Build category map
    let cats: Vec<(String, String)> = query_as::<_, (String, String)>("SELECT id, name FROM budget_categories WHERE user_id = ?")
        .bind(user_id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?
        .into_iter()
        .map(|r| (r.0, r.1.to_lowercase()))
        .collect();
    let cat_map: HashMap<String, String> = cats.into_iter().collect();

    let lines: Vec<&str> = csv_text.split('\n').collect();
    if lines.is_empty() { return Err(AppError::ValidationFailed(vec!["csv required".into()])) }

    let headers = parse_csv_line(lines[0]);
    let col = |name: &str| headers.iter().position(|h| h == name);

    let mut imported = 0;
    let mut indexed = Vec::new();
    let mut preview = Vec::new();
    let mut errors = Vec::new();
    let mut data_idx = 0;

    for (i, line) in lines.iter().enumerate().skip(1) {
        if line.trim().is_empty() { continue; }
        let row = data_idx;
        data_idx += 1;
        let cells = parse_csv_line(line);

        let get_cell = |name: &str| col(name).and_then(|c| cells.get(c)).map(|s| s.trim());

        // Use an async block instead of closure to allow await
        let result: Result<(), String> = async {
            let date_cell = get_cell("date").ok_or("no date information")?;
            let ts = date_cell.parse::<chrono::DateTime<chrono::Utc>>()
                .map_err(|_| "invalid date")?
                .timestamp_millis();
            let date = chrono::DateTime::from_timestamp_millis(ts).unwrap()
                .format("%Y-%m-%d").to_string();

            let desc_cell = get_cell("description");
            let desc = desc_cell.filter(|s| !s.trim().is_empty())
                .unwrap_or(&format!("Imported {}", row + 1))
                .to_string();

            let amt_cell = get_cell("amount").ok_or("can't convert nil into BigDecimal")?;
            let amount = amt_cell.parse::<f64>()
                .map_err(|_| format!("invalid value for BigDecimal(): \"{}\"", amt_cell))?;

            let type_cell = get_cell("type").unwrap_or("expense").to_lowercase();
            let t0 = if type_cell == "income" || type_cell == "expense" { type_cell } else { "income".to_string() };

            let cat_cell = get_cell("category").unwrap_or("");
            let cat_id = cat_map.get(&cat_cell.to_lowercase()).cloned();

            let cur_cell = get_cell("currency").unwrap_or("INR").to_string();
            if !CURRENCY_CODES.contains(&cur_cell.as_str()) {
                return Err("Currency code is not included in the list".into());
            }
            if amount == 0.0 { return Err("Amount must be other than 0".into()); }

            let recurring = get_cell("recurring")
                .map(|s| ["true", "yes", "1"].contains(&s.to_lowercase().as_str()))
                .unwrap_or(false);

            if dry_run {
                preview.push(serde_json::json!({
                    "row": row + 2, "date": date, "description": desc, "amount": amount,
                    "type": t0, "category": get_cell("category").unwrap_or(""),
                    "currency": cur_cell, "recurring": recurring
                }));
            } else {
                let now = now_iso();
                let id = random_uuid();
                query(
                    "INSERT INTO transactions (id, description, amount, transaction_type, transaction_date,
                     currency_code, budget_category_id, merchant, notes, recurring, user_id, created_at, updated_at)
                    VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
                )
                .bind(&id)
                .bind(&desc)
                .bind(amount)
                .bind(&t0)
                .bind(&date)
                .bind(&cur_cell)
                .bind(&cat_id)
                .bind(get_cell("merchant"))
                .bind(get_cell("notes"))
                .bind(if recurring { 1 } else { 0 })
                .bind(user_id)
                .bind(&now)
                .bind(&now)
                .execute(db)
                .await
                .map_err(|e| e.to_string())?;

                indexed.push(IndexableTxn {
                    id: id.clone(),
                    description: desc,
                    merchant: get_cell("merchant").map(|s| s.to_string()),
                    budget_category_id: cat_id,
                });
            }
            imported += 1;
            Ok(())
        }.await;

        if let Err(e) = result {
            errors.push(BulkError { row: row + 2, error: e });
        }
    }

    if !dry_run {
        index_transactions(&ctx.data, user_id, indexed).await;
    }

    let response = BulkCreateResponse {
        dry_run: if dry_run { Some(true) } else { None },
        imported,
        errors,
        preview: if dry_run { Some(preview) } else { None },
    };
    Ok(Response::from_json(&response)?)
}

pub async fn transactions_monthly_totals(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let query_params: MonthlyTotalsQuery = req.query().unwrap_or_default();
    let months = query_params.months.as_deref()
        .map(|s| ruby_to_i(s))
        .unwrap_or(6);

    let mut result = Vec::new();
    if months > 0 {
        let today = chrono::Utc::now();
        let start = chrono::NaiveDate::from_ymd_opt(
            today.year(), today.month() - (months - 1) as u32, 1
        ).unwrap_or_else(|| today.date_naive());
        let start_iso = start.format("%Y-%m-%d").to_string();

        let rows: Vec<MonthlyRow> = query_as::<_, MonthlyRow>(
            "SELECT substr(transaction_date, 1, 7) AS m,
                    SUM(CASE WHEN transaction_type = 'expense' THEN amount ELSE 0 END) AS expenses,
                    SUM(CASE WHEN transaction_type = 'income' THEN amount ELSE 0 END) AS income
             FROM transactions WHERE user_id = ? AND transaction_date >= ?
             GROUP BY substr(transaction_date, 1, 7)"
        )
        .bind(user_id)
        .bind(&start_iso)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;

        let mut grouped = HashMap::new();
        for r in rows {
            grouped.insert(r.m, (num(r.expenses), num(r.income)));
        }

        for i in 0..months {
            let d = chrono::NaiveDate::from_ymd_opt(
                today.year(), today.month() - i as u32, 1
            ).unwrap_or_else(|| today.date_naive());
            let key = d.format("%Y-%m").to_string();
            let label = format!("{} {}", ["Jan","Feb","Mar","Apr","May","Jun","Jul","Aug","Sep","Oct","Nov","Dec"][d.month0() as usize], d.year());
            let (expenses, income) = grouped.get(&key).copied().unwrap_or((0.0, 0.0));
            result.push(MonthlyTotalEntry {
                month: key,
                label,
                expenses,
                income,
                net: round2(income - expenses),
            });
        }
    }

    Ok(Response::from_json(&result)?)
}