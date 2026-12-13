//! Accounts routes — cash accounts with derived balances and transfers.
//! Ported from worker/src/api/accounts.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::{random_uuid, cast_decimal};
use crate::util::{num, round2, symbol_for, now_iso, today_iso, CURRENCY_CODES};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};
use chrono::Datelike;

const ACCOUNT_TYPES: &[&str] = &["bank", "cash", "wallet"];

pub const BALANCE_SQL: &str = r#"
WITH movements AS (
  SELECT account_id AS id,
         SUM(CASE transaction_type
               WHEN 'income' THEN amount
               WHEN 'expense' THEN -amount
               WHEN 'transfer' THEN -amount
               ELSE 0 END) AS delta
    FROM transactions
   WHERE user_id = ? AND account_id IS NOT NULL
   GROUP BY account_id
  UNION ALL
  SELECT transfer_account_id AS id, SUM(amount) AS delta
    FROM transactions
   WHERE user_id = ? AND transfer_account_id IS NOT NULL AND transaction_type = 'transfer'
   GROUP BY transfer_account_id
)
SELECT a.id, a.name, a.account_type, a.currency_code, a.opening_balance,
       a.archived_at, a.created_at, a.updated_at,
       a.opening_balance + COALESCE(SUM(m.delta), 0) AS balance
  FROM accounts a
  LEFT JOIN movements m ON m.id = a.id
 WHERE a.user_id = ? AND a.archived_at IS NULL
 GROUP BY a.id
 ORDER BY a.created_at
"#;

#[derive(Serialize)]
pub struct AccountResponse {
    pub id: String,
    pub name: String,
    pub account_type: String,
    pub currency_code: String,
    pub currency_symbol: &'static str,
    pub opening_balance: f64,
    pub balance: f64,
    pub archived_at: Option<String>,
    pub created_at: String,
}

#[derive(Deserialize, Default)]
struct CreateAccountBody {
    name: Option<String>,
    account_type: Option<String>,
    currency_code: Option<String>,
    opening_balance: Option<serde_json::Value>,
}

#[derive(Deserialize, Default)]
struct UpdateAccountBody {
    name: Option<String>,
    account_type: Option<String>,
    currency_code: Option<String>,
    opening_balance: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct TransferBody {
    destination_account_id: Option<String>,
    amount: Option<serde_json::Value>,
    description: Option<String>,
    transaction_date: Option<String>,
}

#[derive(sqlx::FromRow, Clone)]
struct AccountRow {
    id: String,
    name: String,
    account_type: String,
    currency_code: String,
    opening_balance: Option<f64>,
    archived_at: Option<String>,
    created_at: String,
    updated_at: String,
    balance: Option<f64>,
}

fn account_json(row: AccountRow) -> AccountResponse {
    let cc = row.currency_code.clone();
    AccountResponse {
        id: row.id,
        name: row.name,
        account_type: row.account_type,
        currency_code: cc.clone(),
        currency_symbol: symbol_for(Some(&cc)),
        opening_balance: round2(num(row.opening_balance)),
        balance: round2(num(row.balance)),
        archived_at: row.archived_at,
        created_at: row.created_at,
    }
}

fn validate_account(
    name: Option<&str>,
    account_type: Option<&str>,
    currency_code: Option<&str>,
    opening_balance: Option<f64>,
) -> Vec<String> {
    let mut errs = Vec::new();
    let name = name.unwrap_or("").trim();
    if name.is_empty() {
        errs.push("Name can't be blank".into());
    } else if name.len() > 80 {
        errs.push("Name is too long (maximum 80 characters)".into());
    }

    let account_type = account_type.unwrap_or("bank");
    if !ACCOUNT_TYPES.contains(&account_type) {
        errs.push("Account type is not included in the list".into());
    }

    let currency_code = currency_code.unwrap_or("INR");
    if !CURRENCY_CODES.contains(&currency_code) {
        errs.push("Currency code is not included in the list".into());
    }

    match opening_balance {
        Some(ob) if ob < 0.0 => errs.push("Opening balance must be greater than or equal to 0".into()),
        Some(_) => {}
        None => errs.push("Opening balance must be a number".into()),
    }

    errs
}

fn validate_transfer(
    destination_account_id: Option<&str>,
    amount: Option<f64>,
    transaction_date: Option<&str>,
) -> Vec<String> {
    let mut errs = Vec::new();
    let destination_id = destination_account_id.unwrap_or("").trim();
    if destination_id.is_empty() {
        errs.push("Destination account can't be blank".into());
    }

    match amount {
        Some(amt) if amt <= 0.0 => errs.push("Amount must be greater than 0".into()),
        Some(_) => {}
        None => errs.push("Amount can't be blank".into()),
    }

    let date = match transaction_date {
        Some(d) => d,
        None => &today_iso(),
    };
    if chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_err() {
        errs.push("Transaction date is not a valid date".into());
    }

    errs
}

pub async fn accounts_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let rows: Vec<AccountRow> = query_as::<_, AccountRow>(BALANCE_SQL)
        .bind(user_id)
        .bind(user_id)
        .bind(user_id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;

    let accounts: Vec<AccountResponse> = rows.into_iter().map(account_json).collect();
    Ok(Response::from_json(&accounts)?)
}

pub async fn accounts_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: CreateAccountBody = req.json().await?;
    let name = body.name.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty());
    let account_type = body.account_type.as_deref().map(|s| s.to_string()).or_else(|| Some("bank".into()));
    let currency_code = body.currency_code.as_deref().map(|s| s.to_string()).or_else(|| Some("INR".into()));
    let opening_balance = cast_decimal(body.opening_balance.clone());

    let errs = validate_account(name, account_type.as_deref(), currency_code.as_deref(), opening_balance);
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let now = now_iso();
    let id = random_uuid();

    query(
        "INSERT INTO accounts (id, user_id, name, account_type, currency_code, opening_balance, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)"
    )
    .bind(&id)
    .bind(user_id)
    .bind(name.unwrap())
    .bind(&account_type.unwrap())
    .bind(&currency_code.unwrap())
    .bind(opening_balance.unwrap_or(0.0))
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    let row: Option<AccountRow> = query_as::<_, AccountRow>("SELECT * FROM accounts WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    // A new account has no movements yet, so its balance is its opening balance.
    let mut response_row = row.unwrap();
    response_row.balance = opening_balance;
    Ok(Response::from_json(&account_json(response_row))?.with_status(201))
}

pub async fn accounts_update(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let existing: Option<AccountRow> = query_as::<_, AccountRow>(
        "SELECT * FROM accounts WHERE id = ? AND user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(existing) = existing else { return Err(AppError::NotFound("Record not found".into())); };

    let body: UpdateAccountBody = req.json().await?;

    let name = body.name.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty()).or_else(|| Some(existing.name.as_str()));
    let account_type = body.account_type.as_deref().map(|s| s.to_string()).or_else(|| Some(existing.account_type.clone()));
    let currency_code = body.currency_code.as_deref().map(|s| s.to_string()).or_else(|| Some(existing.currency_code.clone()));
    let opening_balance = cast_decimal(body.opening_balance.clone()).or(existing.opening_balance);

    let errs = validate_account(name, account_type.as_deref(), currency_code.as_deref(), opening_balance);
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    query(
        "UPDATE accounts SET name = ?, account_type = ?, currency_code = ?, opening_balance = ?, updated_at = ?
         WHERE id = ? AND user_id = ?"
    )
    .bind(name.unwrap())
    .bind(&account_type.unwrap())
    .bind(&currency_code.unwrap())
    .bind(opening_balance.unwrap_or(0.0))
    .bind(&now_iso())
    .bind(&id)
    .bind(&user.id)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    let rows: Vec<AccountRow> = query_as::<_, AccountRow>(BALANCE_SQL)
        .bind(&user.id)
        .bind(&user.id)
        .bind(&user.id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;

    let row = rows.into_iter().find(|r| r.id == id).unwrap_or(existing);
    Ok(Response::from_json(&account_json(row))?)
}

pub async fn accounts_delete(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let existing: Option<AccountRow> = query_as::<_, AccountRow>(
        "SELECT * FROM accounts WHERE id = ? AND user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(mut existing) = existing else { return Err(AppError::NotFound("Record not found".into())); };

    if existing.archived_at.is_some() {
        return Ok(Response::from_json(&account_json(existing))?);
    }

    // Get current balance before archiving
    let rows: Vec<AccountRow> = query_as::<_, AccountRow>(BALANCE_SQL)
        .bind(&user.id)
        .bind(&user.id)
        .bind(&user.id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;

    let current = rows.into_iter().find(|r| r.id == id).unwrap_or_else(|| existing.clone());

    let archived_at = now_iso();
    existing.archived_at = Some(archived_at.clone());
    existing.updated_at = archived_at.clone();

    query(
        "UPDATE accounts SET archived_at = ?, updated_at = ? WHERE id = ? AND user_id = ?"
    )
    .bind(&archived_at)
    .bind(&archived_at)
    .bind(&id)
    .bind(&user.id)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    Ok(Response::from_json(&account_json(current))?)
}

pub async fn accounts_transfer(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let source_id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    // Get source account
    let source: Option<AccountRow> = query_as::<_, AccountRow>(
        "SELECT * FROM accounts WHERE id = ? AND user_id = ? AND archived_at IS NULL"
    )
    .bind(&source_id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(source) = source else { return Err(AppError::NotFound("Record not found".into())); };

    let body: TransferBody = req.json().await?;
    let destination_account_id = body.destination_account_id.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty());
    let amount = cast_decimal(body.amount.clone());
    let description = body.description.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty());
    let transaction_date = body.transaction_date.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty()).map(|s| s.to_string()).unwrap_or_else(today_iso);

    let errs = validate_transfer(destination_account_id, amount, Some(&transaction_date));
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let destination_account_id = destination_account_id.unwrap();

    if destination_account_id == source_id {
        return Err(AppError::ValidationFailed(vec!["Source and destination must be different accounts".into()]));
    }

    // Get destination account
    let destination: Option<AccountRow> = query_as::<_, AccountRow>(
        "SELECT * FROM accounts WHERE id = ? AND user_id = ? AND archived_at IS NULL"
    )
    .bind(&destination_account_id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(destination) = destination else { return Err(AppError::NotFound("Record not found".into())); };

    if source.currency_code != destination.currency_code {
        return Err(AppError::ValidationFailed(vec!["Accounts must have the same currency".into()]));
    }

    let now = now_iso();
    let id = random_uuid();
    let transfer_description = description.unwrap_or(&format!("Transfer to {}", destination.name)).to_string();

    query(
        "INSERT INTO transactions (id, description, amount, transaction_type, transaction_date,
         currency_code, account_id, transfer_account_id, user_id, created_at, updated_at)
        VALUES (?, ?, ?, 'transfer', ?, ?, ?, ?, ?, ?, ?)"
    )
    .bind(&id)
    .bind(&transfer_description)
    .bind(amount.unwrap())
    .bind(&transaction_date)
    .bind(&source.currency_code)
    .bind(&source_id)
    .bind(&destination.id)
    .bind(&user.id)
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    // Get updated balances
    let rows: Vec<AccountRow> = query_as::<_, AccountRow>(BALANCE_SQL)
        .bind(&user.id)
        .bind(&user.id)
        .bind(&user.id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;

    let source_updated = rows.iter().find(|r| r.id == source_id).cloned().unwrap_or_else(|| source.clone());
    let dest_updated = rows.iter().find(|r| r.id == destination_account_id).cloned().unwrap_or_else(|| destination.clone());

    let response = serde_json::json!({
        "transaction": {
            "id": id,
            "description": transfer_description,
            "amount": round2(amount.unwrap()),
            "transaction_type": "transfer",
            "transaction_date": transaction_date,
            "currency_code": source.currency_code,
            "account_id": source_id,
            "transfer_account_id": destination.id,
        },
        "source": account_json(source_updated),
        "destination": account_json(dest_updated),
    });

    Ok(Response::from_json(&response)?.with_status(201))
}