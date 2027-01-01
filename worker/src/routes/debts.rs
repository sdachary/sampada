//! Debts routes — index, show, create, update, destroy, simulate.
//! Ported from worker/src/api/debts.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::{random_uuid, cast_decimal};
use crate::util::{num, round1, round2, now_iso, today_iso, symbol_for, add_months_clamped, CURRENCY_CODES, avalanche_plan};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};
use chrono::Datelike;
use std::collections::{HashMap, HashSet};

const DEBT_STATUSES: &[&str] = &["active", "paid", "settled"];

#[derive(Serialize)]
pub struct DebtResponse {
    pub id: String,
    pub name: String,
    pub category: Option<String>,
    pub amount: f64,
    pub interest_rate: Option<f64>,
    pub emi_amount: Option<f64>,
    pub due_date: Option<String>,
    pub status: Option<String>,
    pub paid_amount: f64,
    pub remaining: f64,
    pub progress: f64,
    pub debt_free_date: Option<String>,
    pub months_remaining: i64,
    pub started_at: Option<String>,
    pub notes: Option<String>,
    pub created_at: String,
    pub currency_code: String,
    pub currency_symbol: &'static str,
}

#[derive(Deserialize, Default)]
struct CreateDebtBody {
    name: Option<String>,
    category: Option<String>,
    amount: Option<serde_json::Value>,
    interest_rate: Option<serde_json::Value>,
    emi_amount: Option<serde_json::Value>,
    due_date: Option<String>,
    status: Option<String>,
    started_at: Option<String>,
    paid_amount: Option<serde_json::Value>,
    notes: Option<String>,
    currency_code: Option<String>,
}

#[derive(Deserialize, Default)]
struct UpdateDebtBody {
    name: Option<serde_json::Value>,
    category: Option<serde_json::Value>,
    amount: Option<serde_json::Value>,
    interest_rate: Option<serde_json::Value>,
    emi_amount: Option<serde_json::Value>,
    due_date: Option<serde_json::Value>,
    status: Option<serde_json::Value>,
    started_at: Option<serde_json::Value>,
    paid_amount: Option<serde_json::Value>,
    notes: Option<serde_json::Value>,
    currency_code: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct SimulateBody {
    extra_monthly_payment: Option<serde_json::Value>,
    lump_sum_amount: Option<serde_json::Value>,
    annual_extra: Option<serde_json::Value>,
    custom_extra_payments: Option<Vec<CustomExtraPayment>>,
}

#[derive(Deserialize)]
struct CustomExtraPayment {
    month: Option<serde_json::Value>,
    amount: Option<serde_json::Value>,
}

#[derive(sqlx::FromRow)]
struct DebtRow {
    id: String,
    name: String,
    category: Option<String>,
    amount: Option<f64>,
    interest_rate: Option<f64>,
    emi_amount: Option<f64>,
    due_date: Option<String>,
    status: Option<String>,
    paid_amount: Option<f64>,
    started_at: Option<String>,
    notes: Option<String>,
    created_at: String,
    currency_code: Option<String>,
    user_id: String,
}

fn debt_json(row: DebtRow) -> DebtResponse {
    let amount = num(row.amount);
    let paid = num(row.paid_amount);
    let interest_rate = row.interest_rate;
    let emi = row.emi_amount;
    let remaining = (amount - paid).max(0.0).min(amount);
    let progress = if amount > 0.0 { (paid / amount * 100.0).min(100.0) } else { 0.0 };
    let months_remaining = if let Some(emi) = emi { if emi > 0.0 { (remaining / emi).ceil() as i64 } else { 0 } } else { 0 };
    let debt_free_date = if months_remaining > 0 {
        Some(add_months_clamped(&today_iso(), months_remaining))
    } else {
        None
    };
    let cc = row.currency_code.as_deref().unwrap_or("INR");

    DebtResponse {
        id: row.id,
        name: row.name,
        category: row.category,
        amount,
        interest_rate,
        emi_amount: emi,
        due_date: row.due_date,
        status: row.status,
        paid_amount: paid,
        remaining: round2(remaining),
        progress: round1(progress),
        debt_free_date,
        months_remaining,
        started_at: row.started_at,
        notes: row.notes,
        created_at: row.created_at,
        currency_code: cc.to_string(),
        currency_symbol: symbol_for(Some(cc)),
    }
}

fn validate_debt(
    name: Option<&str>,
    status: Option<&str>,
    currency_code: Option<&str>,
) -> Vec<String> {
    let mut errs = Vec::new();
    if name.map_or(true, |s| s.trim().is_empty()) {
        errs.push("Name can't be blank".into());
    }
    if let Some(s) = status {
        if !DEBT_STATUSES.contains(&s) {
            errs.push("Status is not included in the list".into());
        }
    }
    if let Some(cc) = currency_code {
        if !CURRENCY_CODES.contains(&cc) {
            errs.push("Currency code is not included in the list".into());
        }
    }
    errs
}

pub async fn debts_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let active_only = req.query::<serde_json::Value>().unwrap_or_default()
        .get("active")
        .and_then(|v| v.as_str())
        .map(|s| s == "true" || s == "1")
        .unwrap_or(false);

    let (where_clause, params): (&str, Vec<String>) = if active_only {
        ("WHERE user_id = ? AND status = ?", vec![user_id.clone(), "active".to_string()])
    } else {
        ("WHERE user_id = ?", vec![user_id.clone()])
    };

    let sql = format!("SELECT * FROM debts {} ORDER BY created_at DESC", where_clause);
    let mut q = query_as::<_, DebtRow>(&sql);
    for p in &params {
        q = q.bind(p);
    }
    let rows: Vec<DebtRow> = q.fetch_all(db).await.map_err(AppError::Database)?;

    let debts: Vec<DebtResponse> = rows.into_iter().map(debt_json).collect();
    Ok(Response::from_json(&debts)?)
}

pub async fn debts_show(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let row: Option<DebtRow> = query_as::<_, DebtRow>("SELECT * FROM debts WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    let Some(row) = row else { return Err(AppError::NotFound("Record not found".into())); };
    Ok(Response::from_json(&debt_json(row))?)
}

pub async fn debts_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let name = body.get("name").and_then(|v| v.as_str()).map(|s| s.trim()).filter(|s| !s.is_empty());
    if name.is_none() {
        return Err(AppError::ValidationFailed(vec!["Name can't be blank".into()]));
    }

    let now = now_iso();
    let id = random_uuid();

    let mut sets = Vec::new();
    let mut values: Vec<Option<String>> = [id.clone(), user_id.clone(), name.unwrap().to_string(), now.clone(), now.clone()].into_iter().map(Some).collect();

    let numeric_keys: HashSet<&str> = ["amount", "interest_rate", "emi_amount", "paid_amount"].into_iter().collect();

    for key in ["category", "amount", "interest_rate", "emi_amount", "due_date", "status", "started_at", "paid_amount", "notes", "currency_code"] {
        if let Some(v) = body.get(key) {
            sets.push(key.to_string());
            if v.is_null() {
                values.push(None);
            } else if numeric_keys.contains(key) {
                values.push(Some(crate::util::require_num(v, key)?));
            } else {
                values.push(Some(crate::util::require_str(v, key)?));
            }
        }
    }

    let sql = format!(
        "INSERT INTO debts (id, user_id, name, created_at, updated_at{}{}) VALUES (?, ?, ?, ?, ?{}{})",
        if sets.is_empty() { "" } else { ", " },
        sets.join(", "),
        if sets.is_empty() { "" } else { ", " },
        sets.iter().map(|_| "?").collect::<Vec<_>>().join(", ")
    );

    let mut q = query(&sql);
    for v in &values {
        q = q.bind(v);
    }
    q.execute(db).await.map_err(AppError::Database)?;

    let row: Option<DebtRow> = query_as::<_, DebtRow>("SELECT * FROM debts WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&debt_json(row.unwrap()))?.with_status(201))
}

async fn update_debt_inner(
    db: &crate::db::DbPool,
    user_id: &str,
    id: &str,
    body: serde_json::Value,
) -> AppResult<DebtRow> {
    let existing: Option<DebtRow> = query_as::<_, DebtRow>("SELECT id FROM debts WHERE id = ? AND user_id = ?")
        .bind(id)
        .bind(user_id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    if existing.is_none() {
        return Err(AppError::NotFound("Record not found".into()));
    }

    let mut sets = Vec::new();
    let mut values: Vec<Option<String>> = Vec::new();

    let numeric_keys: HashSet<&str> = ["amount", "interest_rate", "emi_amount", "paid_amount"].into_iter().collect();

    for key in ["name", "category", "amount", "interest_rate", "emi_amount", "due_date", "status", "started_at", "paid_amount", "notes", "currency_code"] {
        if let Some(v) = body.get(key) {
            sets.push(format!("{} = ?", key));
            if v.is_null() {
                values.push(None);
            } else if numeric_keys.contains(key) {
                values.push(Some(crate::util::require_num(v, key)?));
            } else {
                values.push(Some(crate::util::require_str(v, key)?));
            }
        }
    }

    if !sets.is_empty() {
        sets.push("updated_at = ?".to_string());
        values.push(Some(now_iso()));

        let sql = format!("UPDATE debts SET {} WHERE id = ?", sets.join(", "));
        let mut q = query(&sql);
        for v in &values {
            q = q.bind(v);
        }
        q = q.bind(id);
        q.execute(db).await.map_err(AppError::Database)?;
    }

    let row: Option<DebtRow> = query_as::<_, DebtRow>("SELECT * FROM debts WHERE id = ?")
        .bind(id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    Ok(row.unwrap())
}

pub async fn debts_update(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let row = update_debt_inner(db, &user.id, &id, body).await?;
    Ok(Response::from_json(&debt_json(row))?)
}

pub async fn debts_delete(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let existing: Option<DebtRow> = query_as::<_, DebtRow>("SELECT id FROM debts WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    if existing.is_none() {
        return Err(AppError::NotFound("Record not found".into()));
    }

    query("DELETE FROM debts WHERE id = ?")
        .bind(&id)
        .execute(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&serde_json::json!({}))?)
}

pub async fn debts_simulate(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let debt: Option<DebtRow> = query_as::<_, DebtRow>("SELECT * FROM debts WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    let Some(debt) = debt else { return Err(AppError::NotFound("Record not found".into())); };

    let body: SimulateBody = req.json().await?;

    let balance = num(debt.amount) - num(debt.paid_amount);
    let interest_rate = debt.interest_rate.unwrap_or(0.0);
    let emi = debt.emi_amount.unwrap_or(0.0);

    let extra = body.extra_monthly_payment.and_then(|v| v.as_f64()).unwrap_or(0.0);
    let lump_sum = body.lump_sum_amount.and_then(|v| v.as_f64()).unwrap_or(0.0);
    let annual_extra = body.annual_extra.and_then(|v| v.as_f64()).unwrap_or(0.0);

    let mut custom = HashMap::new();
    if let Some(payments) = body.custom_extra_payments {
        for ce in payments {
            let m = ce.month.and_then(|v| v.as_f64()).map(|v| v as i64);
            let amt = ce.amount.and_then(|v| v.as_f64()).unwrap_or(0.0);
            if let Some(month) = m {
                custom.insert(month, amt);
            }
        }
    }

    let debts_data = vec![crate::util::PayoffDebt {
        id: debt.id,
        balance,
        interest_rate,
        min_payment: emi,
    }];

    let result = avalanche_plan(debts_data, crate::util::AvalancheOptions {
        extra_payment: extra,
        lump_sum_amount: lump_sum,
        annual_extra,
        custom_extra_payments: custom,
        strategy: "avalanche".to_string(),
    });

    Ok(Response::from_json(&result)?)
}