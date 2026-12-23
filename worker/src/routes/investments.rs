//! Investments routes — index, create, update, destroy.
//! Ported from worker/src/api/investments.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::{random_uuid, cast_decimal};
use crate::util::{n, now_iso, round2, symbol_for, CURRENCY_CODES};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};

const INVESTMENT_TYPES: &[&str] = &["stock", "etf", "mutual_fund", "bond", "other"];
const EXCHANGES: &[&str] = &["NSE", "BSE", "NYSE", "NASDAQ", "LSE", "TSE", "FRA", "ASX", "HKEX", "TSX", "OTHER"];
const SUB_TYPES: &[&str] = &["Dividend Growth"];

#[derive(sqlx::FromRow)]
struct InvestmentRow {
    id: String,
    portfolio_id: String,
    symbol: Option<String>,
    name: Option<String>,
    investment_type: Option<String>,
    exchange: Option<String>,
    shares: Option<f64>,
    buy_price: Option<f64>,
    current_price: Option<f64>,
    dividend_yield: Option<f64>,
    sector: Option<String>,
    currency_code: String,
    instrument_sub_type: Option<String>,
    rebalance_settings: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(Serialize)]
pub struct InvestmentResponse {
    pub id: String,
    pub portfolio_id: String,
    pub symbol: Option<String>,
    pub name: Option<String>,
    pub shares: f64,
    pub buy_price: f64,
    pub current_price: f64,
    pub current_value: f64,
    pub gain_loss: f64,
    pub gain_loss_pct: f64,
    pub dividend_yield: Option<f64>,
    pub sector: Option<String>,
    pub investment_type: Option<String>,
    pub currency_code: String,
    pub currency_symbol: &'static str,
    pub exchange: Option<String>,
}

#[derive(Deserialize, Default)]
struct CreateInvestmentBody {
    portfolio_id: Option<String>,
    symbol: Option<String>,
    name: Option<String>,
    investment_type: Option<String>,
    exchange: Option<String>,
    instrument_sub_type: Option<String>,
    shares: Option<serde_json::Value>,
    buy_price: Option<serde_json::Value>,
    current_price: Option<serde_json::Value>,
    dividend_yield: Option<serde_json::Value>,
    sector: Option<String>,
    currency_code: Option<String>,
}

#[derive(Deserialize, Default)]
struct UpdateInvestmentBody {
    symbol: Option<serde_json::Value>,
    name: Option<serde_json::Value>,
    shares: Option<serde_json::Value>,
    buy_price: Option<serde_json::Value>,
    current_price: Option<serde_json::Value>,
    dividend_yield: Option<serde_json::Value>,
    sector: Option<serde_json::Value>,
    investment_type: Option<serde_json::Value>,
    exchange: Option<serde_json::Value>,
    currency_code: Option<serde_json::Value>,
    instrument_sub_type: Option<serde_json::Value>,
}

fn investment_json(i: &InvestmentRow) -> InvestmentResponse {
    let shares = n(i.shares);
    let buy_price = n(i.buy_price);
    let current_price = n(i.current_price);
    let current_value = shares * current_price;
    let cost_basis = shares * buy_price;
    let gain_loss = current_value - cost_basis;
    let gain_loss_pct = if cost_basis > 0.0 { round2((gain_loss / cost_basis) * 100.0) } else { 0.0 };
    let cc = i.currency_code.clone();

    InvestmentResponse {
        id: i.id.clone(),
        portfolio_id: i.portfolio_id.clone(),
        symbol: i.symbol.clone(),
        name: i.name.clone(),
        shares: n(i.shares),
        buy_price,
        current_price,
        current_value,
        gain_loss: round2(gain_loss),
        gain_loss_pct: round2(gain_loss_pct),
        dividend_yield: i.dividend_yield,
        sector: i.sector.clone(),
        investment_type: i.investment_type.clone(),
        currency_code: cc.clone(),
        currency_symbol: symbol_for(Some(&cc)),
        exchange: i.exchange.clone(),
    }
}

fn validate_investment(
    investment_type: Option<&str>,
    exchange: Option<&str>,
    instrument_sub_type: Option<&str>,
    currency_code: Option<&str>,
) -> Vec<String> {
    let mut errs = Vec::new();
    if let Some(it) = investment_type {
        if !INVESTMENT_TYPES.contains(&it) {
            errs.push("Investment type is not included in the list".into());
        }
    }
    if let Some(ex) = exchange {
        if !EXCHANGES.contains(&ex) {
            errs.push("Exchange is not included in the list".into());
        }
    }
    if let Some(st) = instrument_sub_type {
        if !SUB_TYPES.contains(&st) {
            errs.push("Instrument sub type is not included in the list".into());
        }
    }
    if let Some(cc) = currency_code {
        if !CURRENCY_CODES.contains(&cc) {
            errs.push("Currency code is not included in the list".into());
        }
    }
    errs
}

pub async fn investments_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let rows: Vec<InvestmentRow> = query_as(
        "SELECT i.* FROM investments i JOIN portfolios p ON p.id = i.portfolio_id WHERE p.user_id = ? ORDER BY i.created_at DESC"
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let investments: Vec<InvestmentResponse> = rows.iter().map(|i| investment_json(i)).collect();
    Ok(Response::from_json(&investments)?)
}

pub async fn investments_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let source = body.get("investment").cloned().unwrap_or(body);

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

    let investment_type = source.get("investment_type").and_then(|v| v.as_str());
    let exchange = source.get("exchange").and_then(|v| v.as_str());
    let instrument_sub_type = source.get("instrument_sub_type").and_then(|v| v.as_str());
    let currency_code = source.get("currency_code").and_then(|v| v.as_str());

    let errs = validate_investment(investment_type, exchange, instrument_sub_type, currency_code);
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let now = now_iso();
    let id = random_uuid();

    query(
        "INSERT INTO investments (id, portfolio_id, symbol, name, investment_type, exchange, shares, buy_price, current_price, dividend_yield, sector, currency_code, instrument_sub_type, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
    )
    .bind(&id)
    .bind(source.get("portfolio_id").and_then(|v| v.as_str()))
    .bind(source.get("symbol").and_then(|v| v.as_str()))
    .bind(source.get("name").and_then(|v| v.as_str()))
    .bind(source.get("investment_type").and_then(|v| v.as_str()))
    .bind(source.get("exchange").and_then(|v| v.as_str()))
    .bind(source.get("shares").and_then(|v| v.as_f64()))
    .bind(source.get("buy_price").and_then(|v| v.as_f64()))
    .bind(source.get("current_price").and_then(|v| v.as_f64()))
    .bind(source.get("dividend_yield").and_then(|v| v.as_f64()))
    .bind(source.get("sector").and_then(|v| v.as_str()))
    .bind(source.get("currency_code").and_then(|v| v.as_str()).unwrap_or("INR"))
    .bind(source.get("instrument_sub_type").and_then(|v| v.as_str()).unwrap_or("Growth"))
    .bind(&now_iso())
    .bind(&now_iso())
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    let row: Option<InvestmentRow> = query_as("SELECT * FROM investments WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&investment_json(&row.unwrap()))?.with_status(201))
}

pub async fn investments_update(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let existing: Option<InvestmentRow> = query_as(
        "SELECT i.* FROM investments i JOIN portfolios p ON p.id = i.portfolio_id WHERE i.id = ? AND p.user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(existing) = existing else { return Err(AppError::NotFound("Record not found".into())); };

    let body: serde_json::Value = req.json().await?;
    let source = body.get("investment").cloned().unwrap_or(body);

    let has = |k: &str| source.get(k).is_some();

    let symbol = if has("symbol") { source.get("symbol").and_then(|v| v.as_str()) } else { existing.symbol.as_deref() };
    let name = if has("name") { source.get("name").and_then(|v| v.as_str()) } else { existing.name.as_deref() };
    let shares = if has("shares") { source.get("shares").and_then(|v| v.as_f64()) } else { existing.shares };
    let buy_price = if has("buy_price") { source.get("buy_price").and_then(|v| v.as_f64()) } else { existing.buy_price };
    let current_price = if has("current_price") { source.get("current_price").and_then(|v| v.as_f64()) } else { existing.current_price };
    let dividend_yield = if has("dividend_yield") { source.get("dividend_yield").and_then(|v| v.as_f64()) } else { existing.dividend_yield };
    let sector = if has("sector") { source.get("sector").and_then(|v| v.as_str()) } else { existing.sector.as_deref() };
    let investment_type = if has("investment_type") { source.get("investment_type").and_then(|v| v.as_str()) } else { existing.investment_type.as_deref() };
    let exchange = if has("exchange") { source.get("exchange").and_then(|v| v.as_str()) } else { existing.exchange.as_deref() };
    let currency_code = if has("currency_code") { source.get("currency_code").and_then(|v| v.as_str()) } else { Some(existing.currency_code.as_str()) };
    let instrument_sub_type = if has("instrument_sub_type") { source.get("instrument_sub_type").and_then(|v| v.as_str()) } else { existing.instrument_sub_type.as_deref() };

    let errs = validate_investment(investment_type, exchange, instrument_sub_type, currency_code);
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let mut sets = Vec::new();
    let mut values: Vec<String> = Vec::new();

    macro_rules! put {
        ($key:expr, $val:expr) => {
            sets.push(format!("{} = ?", $key));
            values.push($val);
        };
    }

    if has("symbol") { put!("symbol", symbol.unwrap().to_string()); }
    if has("name") { put!("name", name.unwrap().to_string()); }
    if has("shares") { put!("shares", shares.unwrap().to_string()); }
    if has("buy_price") { put!("buy_price", buy_price.unwrap().to_string()); }
    if has("current_price") { put!("current_price", current_price.unwrap().to_string()); }
    if has("dividend_yield") { put!("dividend_yield", dividend_yield.unwrap().to_string()); }
    if has("sector") { put!("sector", sector.unwrap().to_string()); }
    if has("investment_type") { put!("investment_type", investment_type.unwrap().to_string()); }
    if has("exchange") { put!("exchange", exchange.unwrap().to_string()); }
    if has("currency_code") { put!("currency_code", currency_code.unwrap().to_string()); }
    if has("instrument_sub_type") { put!("instrument_sub_type", instrument_sub_type.unwrap().to_string()); }

    if !sets.is_empty() {
        sets.push("updated_at = ?".to_string());
        values.push(now_iso());
        let sql = format!("UPDATE investments SET {} WHERE id = ?", sets.join(", "));
        let mut q = query(&sql);
        for v in &values { q = q.bind(v); }
        q = q.bind(&id);
        q.execute(db).await.map_err(AppError::Database)?;
    }

    let row: Option<InvestmentRow> = query_as("SELECT * FROM investments WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&investment_json(&row.unwrap()))?)
}

pub async fn investments_delete(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let result = query(
        "DELETE FROM investments WHERE id = ? AND portfolio_id IN (SELECT id FROM portfolios WHERE user_id = ?)"
    )
    .bind(&id)
    .bind(&user.id)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    if result.rows_affected == 0 {
        return Err(AppError::NotFound("Record not found".into()));
    }
    Ok(Response::from_json(&serde_json::json!({}))?)
}