//! DividendSips routes — index, show, create, update, destroy, suggest.
//! Ported from worker/src/api/dividend_sips.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::random_uuid;
use crate::util::{n, now_iso, round2, today_iso};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};

const FREQUENCIES: &[&str] = &["monthly", "quarterly", "yearly"];

#[derive(sqlx::FromRow)]
struct SipRow {
    id: String,
    portfolio_id: String,
    name: Option<String>,
    amount: Option<f64>,
    frequency: String,
    status: Option<String>,
    target_income: Option<f64>,
    next_execution: Option<String>,
    currency_code: Option<String>,
    created_at: String,
}

#[derive(Serialize)]
pub struct SipResponse {
    pub id: String,
    pub portfolio_id: String,
    pub name: Option<String>,
    pub amount: f64,
    pub monthly_investment: f64,
    pub frequency: String,
    pub status: Option<String>,
    pub target_income: Option<f64>,
    pub monthly_contribution: f64,
    pub projected_annual_income: f64,
    pub next_execution: Option<String>,
    pub created_at: String,
    pub currency_code: String,
    pub currency_symbol: String,
}

#[derive(Deserialize, Default)]
struct CreateSipBody {
    portfolio_id: Option<String>,
    name: Option<String>,
    amount: Option<serde_json::Value>,
    frequency: Option<String>,
    status: Option<String>,
    target_income: Option<serde_json::Value>,
    next_execution: Option<String>,
    currency_code: Option<String>,
}

#[derive(Deserialize, Default)]
struct UpdateSipBody {
    name: Option<serde_json::Value>,
    amount: Option<serde_json::Value>,
    frequency: Option<serde_json::Value>,
    status: Option<serde_json::Value>,
    target_income: Option<serde_json::Value>,
    next_execution: Option<serde_json::Value>,
    currency_code: Option<serde_json::Value>,
}

#[derive(Deserialize, Default)]
struct SuggestQuery {
    monthly_investment: Option<String>,
    years: Option<String>,
}

fn sip_json(s: &SipRow) -> SipResponse {
    let amount = n(s.amount);
    let monthly_investment = amount;
    let monthly_contribution = match s.frequency.as_str() {
        "quarterly" => amount / 3.0,
        "yearly" => amount / 12.0,
        _ => amount,
    };
    let projected = monthly_contribution * 12.0 * 0.04;
    let cc = s.currency_code.clone().unwrap_or_else(|| "INR".to_string());

    SipResponse {
        id: s.id.clone(),
        portfolio_id: s.portfolio_id.clone(),
        name: s.name.clone(),
        amount,
        monthly_investment,
        frequency: s.frequency.clone(),
        status: s.status.clone(),
        target_income: s.target_income,
        monthly_contribution,
        projected_annual_income: round2(projected),
        next_execution: s.next_execution.clone(),
        created_at: s.created_at.clone(),
        currency_code: cc.clone(),
        currency_symbol: cc.clone(),
    }
}

fn validate_sip(
    amount: Option<f64>,
    frequency: Option<&str>,
) -> Vec<String> {
    let mut errs = Vec::new();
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

pub async fn dividend_sips_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let rows: Vec<SipRow> = query_as(
        "SELECT s.* FROM dividend_sips s JOIN portfolios p ON p.id = s.portfolio_id WHERE p.user_id = ? ORDER BY s.created_at DESC"
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let sips: Vec<SipResponse> = rows.iter().map(|s| sip_json(s)).collect();
    Ok(Response::from_json(&sips)?)
}

pub async fn dividend_sips_show(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let row: Option<SipRow> = query_as(
        "SELECT s.* FROM dividend_sips s JOIN portfolios p ON p.id = s.portfolio_id WHERE s.id = ? AND p.user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(row) = row else { return Err(AppError::NotFound("Record not found".into())); };
    Ok(Response::from_json(&sip_json(&row))?)
}

pub async fn dividend_sips_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let source = body.get("dividend_sip").cloned().unwrap_or(body);

    let portfolio_id = source.get("portfolio_id").and_then(|v| v.as_str());
    if portfolio_id.is_none() {
        return Err(AppError::ValidationFailed(vec!["Portfolio is required".into()]));
    }

    let portfolio: Option<(String,)> = query_as(
        "SELECT id FROM portfolios WHERE id = ? AND user_id = ?"
    )
    .bind(portfolio_id.unwrap())
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    if portfolio.is_none() {
        return Err(AppError::NotFound("Record not found".into()));
    }

    let amount = source.get("amount").and_then(|v| v.as_f64());
    let frequency = source.get("frequency").and_then(|v| v.as_str());

    let errs = validate_sip(amount, frequency);
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let now = now_iso();
    let id = random_uuid();

    query(
        "INSERT INTO dividend_sips (id, portfolio_id, name, amount, frequency, status, target_income, next_execution, currency_code, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
    )
    .bind(&id)
    .bind(portfolio_id.unwrap())
    .bind(source.get("name").and_then(|v| v.as_str()))
    .bind(amount)
    .bind(frequency.unwrap())
    .bind(source.get("status").and_then(|v| v.as_str()).unwrap_or("active"))
    .bind(source.get("target_income").and_then(|v| v.as_f64()))
    .bind(source.get("next_execution").and_then(|v| v.as_str()))
    .bind(source.get("currency_code").and_then(|v| v.as_str()).unwrap_or("INR"))
    .bind(&now_iso())
    .bind(&now_iso())
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    let row: Option<SipRow> = query_as("SELECT * FROM dividend_sips WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&sip_json(&row.unwrap()))?.with_status(201))
}

pub async fn dividend_sips_update(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let existing: Option<SipRow> = query_as(
        "SELECT s.* FROM dividend_sips s JOIN portfolios p ON p.id = s.portfolio_id WHERE s.id = ? AND p.user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(existing) = existing else { return Err(AppError::NotFound("Record not found".into())); };

    let body: serde_json::Value = req.json().await?;
    let source = body.get("dividend_sip").cloned().unwrap_or(body);

    let has = |k: &str| source.get(k).is_some();

    let name = if has("name") { source.get("name").and_then(|v| v.as_str()) } else { existing.name.as_deref() };
    let amount = if has("amount") { source.get("amount").and_then(|v| v.as_f64()) } else { existing.amount };
    let frequency = if has("frequency") { source.get("frequency").and_then(|v| v.as_str()) } else { Some(existing.frequency.as_str()) };
    let status = if has("status") { source.get("status").and_then(|v| v.as_str()) } else { existing.status.as_deref() };
    let target_income = if has("target_income") { source.get("target_income").and_then(|v| v.as_f64()) } else { existing.target_income };
    let next_execution = if has("next_execution") { source.get("next_execution").and_then(|v| v.as_str()) } else { existing.next_execution.as_deref() };
    let currency_code = if has("currency_code") { source.get("currency_code").and_then(|v| v.as_str()).map(|s| s.to_string()) } else { existing.currency_code.clone() };

    let errs = validate_sip(amount, frequency);
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let mut sets = Vec::new();
    let mut values: Vec<String> = Vec::new();

    if has("name") { sets.push("name = ?"); values.push(name.unwrap().to_string()); }
    if has("amount") || has("monthly_investment") {
        sets.push("amount = ?");
        values.push(amount.unwrap().to_string());
    }
    if has("frequency") { sets.push("frequency = ?"); values.push(frequency.unwrap().to_string()); }
    if has("status") { sets.push("status = ?"); values.push(status.unwrap().to_string()); }
    if has("target_income") { sets.push("target_income = ?"); values.push(target_income.unwrap().to_string()); }
    if has("next_execution") { sets.push("next_execution = ?"); values.push(next_execution.unwrap().to_string()); }
    if has("currency_code") { sets.push("currency_code = ?"); values.push(currency_code.unwrap().to_string()); }

    if !sets.is_empty() {
        sets.push("updated_at = ?");
        values.push(now_iso());
        let sql = format!("UPDATE dividend_sips SET {} WHERE id = ?", sets.join(", "));
        let mut q = query(&sql);
        for v in &values { q = q.bind(v); }
        q = q.bind(&id);
        q.execute(db).await.map_err(AppError::Database)?;
    }

    let row: Option<SipRow> = query_as("SELECT * FROM dividend_sips WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&sip_json(&row.unwrap()))?)
}

pub async fn dividend_sips_delete(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let result = query(
        "DELETE FROM dividend_sips WHERE id = ? AND portfolio_id IN (SELECT id FROM portfolios WHERE user_id = ?)"
    )
    .bind(&id)
    .bind(&user.id)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    if result.rows_affected == 0 {
        return Err(AppError::NotFound("Record not found".into()));
    }
    Ok(Response::empty()?.with_status(204))
}

pub async fn dividend_sips_suggest(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let row: Option<SipRow> = query_as(
        "SELECT s.* FROM dividend_sips s JOIN portfolios p ON p.id = s.portfolio_id WHERE s.id = ? AND p.user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(row) = row else { return Err(AppError::NotFound("Record not found".into())); };

    let query_params: SuggestQuery = req.query().unwrap_or_default();
    let monthly = query_params.monthly_investment
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or_else(|| n(row.amount));

    let years = query_params.years
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(10.0);

    let target = monthly * 12.0 * years * 0.04;

    Ok(Response::from_json(&serde_json::json!({
        "stocks": [],
        "target_income": round2(target),
        "disclaimer": "Dividend Scrip suggestions are for informational purposes only.",
    }))?)
}