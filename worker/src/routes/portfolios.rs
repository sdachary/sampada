//! Portfolios routes — index, show, create, update, destroy, rebalance, rebalance_v2,
//! rebalance_config, import_investments, rebalance_v2_execute.
//! Ported from worker/src/api/portfolios.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::{random_uuid, cast_decimal};
use crate::util::{n, num, nf, round2, round4, now_iso, symbol_for, parse_csv_line, CURRENCY_CODES};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};
use std::collections::HashMap;

const CONFIG_NUMERIC_KEYS: &[&str] = &[
    "contribution", "dividend_ratio", "growth_ratio", "dip_threshold", "dip_boost",
    "trend_down_penalty", "momentum_tilt", "max_position_weight", "max_sector_weight",
    "max_add_share", "fee_reserve_pct", "min_order_value", "max_orders",
    "monthly_fixed_expenses",
];
const ALLOCATION_METHODS: &[&str] = &["FIXED_SPLIT", "TARGET_DRIFT"];

#[derive(sqlx::FromRow)]
struct PortfolioRow {
    id: String,
    name: String,
    goal: Option<String>,
    risk_tolerance: Option<f64>,
    currency_code: String,
    target_allocation: Option<String>,
    current_allocation: Option<String>,
    created_at: String,
}

#[derive(sqlx::FromRow)]
struct InvRow {
    id: String,
    symbol: Option<String>,
    name: Option<String>,
    investment_type: Option<String>,
    exchange: Option<String>,
    shares: Option<f64>,
    buy_price: Option<f64>,
    current_price: Option<f64>,
    dividend_yield: Option<f64>,
    sector: Option<String>,
    sector_id: Option<String>,
    currency_code: String,
    instrument_sub_type: Option<String>,
    rebalance_settings: Option<String>,
}

#[derive(sqlx::FromRow)]
struct SipRow {
    id: String,
    amount: Option<f64>,
    frequency: String,
    status: Option<String>,
    target_income: Option<f64>,
    next_execution: Option<String>,
}

#[derive(sqlx::FromRow, Clone)]
struct ConfigRow {
    contribution: Option<f64>,
    dividend_ratio: Option<f64>,
    growth_ratio: Option<f64>,
    dip_threshold: Option<f64>,
    dip_boost: Option<f64>,
    trend_down_penalty: Option<f64>,
    momentum_tilt: Option<f64>,
    max_position_weight: Option<f64>,
    max_sector_weight: Option<f64>,
    max_add_share: Option<f64>,
    fee_reserve_pct: Option<f64>,
    min_order_value: Option<f64>,
    max_orders: Option<i64>,
    target_mode: Option<String>,
    monthly_fixed_expenses: Option<f64>,
    allocation_method: Option<String>,
}

#[derive(Serialize)]
pub struct PortfolioResponse {
    pub id: String,
    pub name: String,
    pub goal: Option<String>,
    pub risk_tolerance: Option<f64>,
    pub total_value: f64,
    pub allocation_summary: AllocationSummary,
    pub investments: Vec<InvestmentResponse>,
    pub dividend_sips: Vec<SipResponse>,
    pub rebalance_config: Option<ConfigResponse>,
    pub created_at: String,
}

#[derive(Serialize)]
pub struct AllocationSummary {
    pub sectors: HashMap<String, f64>,
    pub dividend_sips: f64,
}

#[derive(Serialize)]
pub struct InvestmentResponse {
    pub id: String,
    pub symbol: Option<String>,
    pub name: Option<String>,
    pub investment_type: Option<String>,
    pub exchange: Option<String>,
    pub shares: f64,
    pub buy_price: f64,
    pub current_price: f64,
    pub current_value: f64,
    pub cost_basis: f64,
    pub gain_loss: f64,
    pub gain_loss_pct: f64,
    pub dividend_yield: f64,
    pub sector: Option<String>,
    pub sector_id: Option<String>,
    pub currency_code: String,
    pub instrument_sub_type: Option<String>,
    pub rebalance_settings: HashMap<String, serde_json::Value>,
}

#[derive(Serialize)]
pub struct SipResponse {
    pub id: String,
    pub amount: f64,
    pub frequency: String,
    pub status: Option<String>,
    pub target_income: Option<f64>,
    pub next_execution: Option<String>,
}

#[derive(Serialize)]
pub struct ConfigResponse {
    pub contribution: f64,
    pub dividend_ratio: f64,
    pub growth_ratio: f64,
    pub dip_threshold: f64,
    pub dip_boost: f64,
    pub trend_down_penalty: f64,
    pub momentum_tilt: f64,
    pub max_position_weight: f64,
    pub max_sector_weight: f64,
    pub max_add_share: f64,
    pub fee_reserve_pct: f64,
    pub min_order_value: f64,
    pub max_orders: Option<i64>,
    pub target_mode: Option<String>,
    pub monthly_fixed_expenses: f64,
    pub allocation_method: Option<String>,
}

#[derive(Deserialize, Default)]
struct CreatePortfolioBody {
    name: Option<String>,
    risk_tolerance: Option<serde_json::Value>,
    goal: Option<String>,
    currency_code: Option<String>,
    target_allocation: Option<serde_json::Value>,
    current_allocation: Option<serde_json::Value>,
}

#[derive(Deserialize, Default)]
struct UpdatePortfolioBody {
    name: Option<serde_json::Value>,
    risk_tolerance: Option<serde_json::Value>,
    goal: Option<serde_json::Value>,
    currency_code: Option<serde_json::Value>,
    target_allocation: Option<serde_json::Value>,
    current_allocation: Option<serde_json::Value>,
}

#[derive(Deserialize, Default)]
struct RebalanceConfigPatch {
    contribution: Option<serde_json::Value>,
    dividend_ratio: Option<serde_json::Value>,
    growth_ratio: Option<serde_json::Value>,
    dip_threshold: Option<serde_json::Value>,
    dip_boost: Option<serde_json::Value>,
    trend_down_penalty: Option<serde_json::Value>,
    momentum_tilt: Option<serde_json::Value>,
    max_position_weight: Option<serde_json::Value>,
    max_sector_weight: Option<serde_json::Value>,
    max_add_share: Option<serde_json::Value>,
    fee_reserve_pct: Option<serde_json::Value>,
    min_order_value: Option<serde_json::Value>,
    max_orders: Option<serde_json::Value>,
    target_mode: Option<serde_json::Value>,
    monthly_fixed_expenses: Option<serde_json::Value>,
    allocation_method: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct ImportInvestmentsBody {
    csv: Option<String>,
    preview: Option<bool>,
}

fn parse_rebalance_settings(raw: Option<&str>) -> HashMap<String, serde_json::Value> {
    raw.and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default()
}

fn to_engine_config(config: &ConfigRow) -> ConfigResponse {
    ConfigResponse {
        contribution: n(config.contribution),
        dividend_ratio: n(config.dividend_ratio),
        growth_ratio: n(config.growth_ratio),
        dip_threshold: n(config.dip_threshold),
        dip_boost: n(config.dip_boost),
        trend_down_penalty: n(config.trend_down_penalty),
        momentum_tilt: n(config.momentum_tilt),
        max_position_weight: n(config.max_position_weight),
        max_sector_weight: n(config.max_sector_weight),
        max_add_share: n(config.max_add_share),
        fee_reserve_pct: n(config.fee_reserve_pct),
        min_order_value: n(config.min_order_value),
        max_orders: config.max_orders,
        target_mode: config.target_mode.clone(),
        monthly_fixed_expenses: n(config.monthly_fixed_expenses),
        allocation_method: config.allocation_method.clone(),
    }
}

fn config_defaults() -> ConfigRow {
    ConfigRow {
        contribution: Some(21000.0),
        dividend_ratio: Some(0.6),
        growth_ratio: Some(0.4),
        dip_threshold: Some(-0.10),
        dip_boost: Some(1.25),
        trend_down_penalty: Some(0.5),
        momentum_tilt: Some(0.25),
        max_position_weight: Some(0.10),
        max_sector_weight: Some(0.25),
        max_add_share: Some(0.30),
        fee_reserve_pct: Some(0.003),
        min_order_value: Some(500.0),
        max_orders: Some(8),
        target_mode: Some("equal".to_string()),
        monthly_fixed_expenses: Some(0.0),
        allocation_method: Some("FIXED_SPLIT".to_string()),
    }
}

fn config_candidate(base: Option<ConfigRow>, patch: &serde_json::Value) -> ConfigRow {
    let mut out = config_defaults();
    if let Some(base) = base {
        // Copy all fields from base
        out.contribution = base.contribution;
        out.dividend_ratio = base.dividend_ratio;
        out.growth_ratio = base.growth_ratio;
        out.dip_threshold = base.dip_threshold;
        out.dip_boost = base.dip_boost;
        out.trend_down_penalty = base.trend_down_penalty;
        out.momentum_tilt = base.momentum_tilt;
        out.max_position_weight = base.max_position_weight;
        out.max_sector_weight = base.max_sector_weight;
        out.max_add_share = base.max_add_share;
        out.fee_reserve_pct = base.fee_reserve_pct;
        out.min_order_value = base.min_order_value;
        out.max_orders = base.max_orders;
        out.monthly_fixed_expenses = base.monthly_fixed_expenses;
        out.target_mode = base.target_mode;
        out.allocation_method = base.allocation_method;
    }

    if let Some(obj) = patch.as_object() {
        for (key, value) in obj {
            match key.as_str() {
                "contribution" => out.contribution = value.as_f64(),
                "dividend_ratio" => out.dividend_ratio = value.as_f64(),
                "growth_ratio" => out.growth_ratio = value.as_f64(),
                "dip_threshold" => out.dip_threshold = value.as_f64(),
                "dip_boost" => out.dip_boost = value.as_f64(),
                "trend_down_penalty" => out.trend_down_penalty = value.as_f64(),
                "momentum_tilt" => out.momentum_tilt = value.as_f64(),
                "max_position_weight" => out.max_position_weight = value.as_f64(),
                "max_sector_weight" => out.max_sector_weight = value.as_f64(),
                "max_add_share" => out.max_add_share = value.as_f64(),
                "fee_reserve_pct" => out.fee_reserve_pct = value.as_f64(),
                "min_order_value" => out.min_order_value = value.as_f64(),
                "max_orders" => out.max_orders = value.as_i64(),
                "monthly_fixed_expenses" => out.monthly_fixed_expenses = value.as_f64(),
                "target_mode" => out.target_mode = value.as_str().map(|s| s.to_string()),
                "allocation_method" => out.allocation_method = value.as_str().map(|s| s.to_string()),
                _ => {}
            }
        }
    }
    out
}

fn validate_config(config: &ConfigRow) -> Vec<String> {
    let mut errs = Vec::new();
    macro_rules! gte0 {
        ($field:ident, $label:expr) => {
            if config.$field.is_none() {
                errs.push(format!("{} is not a number", $label));
            } else if config.$field.unwrap() < 0.0 {
                errs.push(format!("{} must be greater than or equal to 0", $label));
            }
        };
    }
    macro_rules! bounded {
        ($field:ident, $label:expr, $max:expr) => {
            if config.$field.is_none() {
                errs.push(format!("{} is not a number", $label));
            } else {
                let x = config.$field.unwrap();
                if x <= 0.0 {
                    errs.push(format!("{} must be greater than 0", $label));
                }
                if x > $max {
                    errs.push(format!("{} must be less than or equal to {}", $label, $max));
                }
            }
        };
    }
    gte0!(contribution, "Contribution");
    gte0!(dividend_ratio, "Dividend ratio");
    gte0!(growth_ratio, "Growth ratio");
    if n(config.dividend_ratio) <= 0.0 && n(config.growth_ratio) <= 0.0 {
        errs.push("At least one of dividend_ratio or growth_ratio must be greater than zero".into());
    }
    if config.target_mode.as_deref().map_or(true, |v| !["equal", "current", "invested"].contains(&v)) {
        errs.push("Target mode is not included in the list".into());
    }
    bounded!(max_position_weight, "Max position weight", 1.0);
    bounded!(max_sector_weight, "Max sector weight", 1.0);
    bounded!(max_add_share, "Max add share", 1.0);
    gte0!(fee_reserve_pct, "Fee reserve pct");
    if config.fee_reserve_pct.unwrap_or(0.0) > 0.1 {
        errs.push("Fee reserve pct must be less than or equal to 0.1".into());
    }
    gte0!(min_order_value, "Min order value");
    // max_orders is Option<i64>, handle separately
    if config.max_orders.is_none() {
        errs.push("Max orders is not a number".into());
    } else {
        let x = config.max_orders.unwrap();
        if x <= 0 {
            errs.push("Max orders must be greater than 0".into());
        }
        if x > 1000 {
            errs.push("Max orders must be less than or equal to 1000".into());
        }
    }
    gte0!(monthly_fixed_expenses, "Monthly fixed expenses");
    if config.allocation_method.as_deref().map_or(true, |v| !ALLOCATION_METHODS.contains(&v)) {
        errs.push("Allocation method is not included in the list".into());
    }
    errs
}

async fn save_config(
    db: &crate::db::DbPool,
    portfolio_id: &str,
    config: &ConfigRow,
) -> AppResult<ConfigRow> {
    let now = now_iso();
    let values: Vec<Option<f64>> = vec![
        config.contribution,
        config.dividend_ratio,
        config.growth_ratio,
        config.dip_threshold,
        config.dip_boost,
        config.trend_down_penalty,
        config.momentum_tilt,
        config.max_position_weight,
        config.max_sector_weight,
        config.max_add_share,
        config.fee_reserve_pct,
        config.min_order_value,
        config.monthly_fixed_expenses,
    ];
    let mut cols = CONFIG_NUMERIC_KEYS.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    cols.push("target_mode".to_string());
    cols.push("allocation_method".to_string());

    let existing: Option<(String,)> = query_as("SELECT id FROM rebalance_configs WHERE portfolio_id = ?")
        .bind(portfolio_id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    if let Some(_) = existing {
        let mut sets = Vec::new();
        for col in &cols {
            sets.push(format!("{} = ?", col));
        }
        sets.push("updated_at = ?".to_string());
        let sql = format!("UPDATE rebalance_configs SET {} WHERE portfolio_id = ?", sets.join(", "));
        let mut q = query(&sql);
        for v in &values {
            q = q.bind(v);
        }
        q = q.bind(config.target_mode.as_deref()).bind(config.allocation_method.as_deref());
        q = q.bind(&now).bind(portfolio_id);
        q.execute(db).await.map_err(AppError::Database)?;
    } else {
        let id = random_uuid();
        let mut cols_all = vec!["id".to_string(), "portfolio_id".to_string()];
        cols_all.extend(cols.clone());
        cols_all.push("created_at".to_string());
        cols_all.push("updated_at".to_string());
        let placeholders = cols_all.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
        let sql = format!("INSERT INTO rebalance_configs ({}) VALUES ({})", cols_all.join(", "), placeholders);
        let mut q = query(&sql).bind(&id).bind(portfolio_id);
        for v in &values {
            q = q.bind(v);
        }
        q = q.bind(config.target_mode.as_deref()).bind(config.allocation_method.as_deref());
        q = q.bind(&now).bind(&now);
        q.execute(db).await.map_err(AppError::Database)?;
    }
    Ok((*config).clone())
}

fn to_holding_position(inv: &InvRow) -> HashMap<String, serde_json::Value> {
    let s = parse_rebalance_settings(inv.rebalance_settings.as_deref());
    let mut out = HashMap::new();
    out.insert("instrument".to_string(), serde_json::json!(inv.symbol));
    out.insert("quantity".to_string(), serde_json::json!(n(inv.shares)));
    out.insert("avgCost".to_string(), serde_json::json!(n(inv.buy_price)));
    out.insert("ltp".to_string(), serde_json::json!(n(inv.current_price)));
    out.insert("type".to_string(), serde_json::json!(inv.instrument_sub_type));
    let sector = inv.sector.clone().or_else(|| s.get("sector").and_then(|v| v.as_str().map(|s| s.to_string()))).unwrap_or_default();
    out.insert("sector".to_string(), serde_json::json!(sector));
    out.insert("targetWeight".to_string(), serde_json::json!(s.get("targetWeight").and_then(|v| v.as_f64())));
    out.insert("conviction".to_string(), serde_json::json!(s.get("conviction").and_then(|v| v.as_bool()).unwrap_or(false)));
    out.insert("paused".to_string(), serde_json::json!(s.get("paused").and_then(|v| v.as_bool()).unwrap_or(false)));
    out.insert("trend".to_string(), serde_json::json!(s.get("trend").and_then(|v| v.as_str()).unwrap_or("")));
    out.insert("mom6m".to_string(), serde_json::json!(s.get("mom6m").and_then(|v| v.as_f64())));
    out.insert("dividendYield".to_string(), serde_json::json!(n(inv.dividend_yield) / 100.0));
    out
}

fn nested_investment_json(inv: &InvRow) -> InvestmentResponse {
    let shares = n(inv.shares);
    let current_price = n(inv.current_price);
    let buy_price = n(inv.buy_price);
    let current_value = shares * current_price;
    let cost_basis = shares * buy_price;
    let gain_loss = current_value - cost_basis;
    let gain_loss_pct = if cost_basis <= 0.0 { 0.0 } else { round2((gain_loss / cost_basis) * 100.0) };

    InvestmentResponse {
        id: inv.id.clone(),
        symbol: inv.symbol.clone(),
        name: inv.name.clone(),
        investment_type: inv.investment_type.clone(),
        exchange: inv.exchange.clone(),
        shares,
        buy_price,
        current_price,
        current_value: round2(current_value),
        cost_basis: round2(cost_basis),
        gain_loss: round2(gain_loss),
        gain_loss_pct,
        dividend_yield: n(inv.dividend_yield),
        sector: inv.sector.clone(),
        sector_id: inv.sector_id.clone(),
        currency_code: inv.currency_code.clone(),
        instrument_sub_type: inv.instrument_sub_type.clone(),
        rebalance_settings: parse_rebalance_settings(inv.rebalance_settings.as_deref()),
    }
}

async fn portfolio_json(
    db: &crate::db::DbPool,
    portfolio: &PortfolioRow,
) -> AppResult<PortfolioResponse> {
    let invs: Vec<InvRow> = query_as("SELECT * FROM investments WHERE portfolio_id = ? ORDER BY rowid")
        .bind(&portfolio.id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;

    let sips: Vec<SipRow> = query_as("SELECT id, amount, frequency, status, target_income, next_execution FROM dividend_sips WHERE portfolio_id = ? ORDER BY rowid")
        .bind(&portfolio.id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;

    let config: Option<ConfigRow> = query_as("SELECT * FROM rebalance_configs WHERE portfolio_id = ?")
        .bind(&portfolio.id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    let total_value: f64 = invs.iter().map(|i| n(i.shares) * n(i.current_price)).sum();

    let mut sectors: HashMap<String, f64> = HashMap::new();
    for i in &invs {
        let key = i.sector.clone().unwrap_or_default();
        *sectors.entry(key).or_default() += n(i.shares) * n(i.current_price);
    }

    let sip_total: f64 = sips.iter().map(|s| n(s.amount)).sum();

    Ok(PortfolioResponse {
        id: portfolio.id.clone(),
        name: portfolio.name.clone(),
        goal: portfolio.goal.clone(),
        risk_tolerance: portfolio.risk_tolerance,
        total_value,
        allocation_summary: AllocationSummary {
            sectors,
            dividend_sips: sip_total,
        },
        investments: invs.into_iter().map(|i| nested_investment_json(&i)).collect(),
        dividend_sips: sips.into_iter().map(|s| SipResponse {
            id: s.id,
            amount: n(s.amount),
            frequency: s.frequency.clone(),
            status: s.status.clone(),
            target_income: s.target_income,
            next_execution: s.next_execution,
        }).collect(),
        rebalance_config: config.map(|c| to_engine_config(&c)),
        created_at: portfolio.created_at.clone(),
    })
}

fn validate_portfolio(
    name: Option<&str>,
    risk_tolerance: Option<f64>,
    goal: Option<&str>,
    currency_code: Option<&str>,
) -> Vec<String> {
    let mut errs = Vec::new();
    if name.map_or(true, |s| s.trim().is_empty()) {
        errs.push("Name can't be blank".into());
    }
    if let Some(rt) = risk_tolerance {
        if rt <= 0.0 { errs.push("Risk tolerance must be greater than 0".into()); }
        if rt > 1.0 { errs.push("Risk tolerance must be less than or equal to 1".into()); }
    }
    if let Some(g) = goal {
        if !["growth", "income", "balanced", "conservative"].contains(&g) {
            errs.push("Goal is not included in the list".into());
        }
    }
    if let Some(cc) = currency_code {
        if !CURRENCY_CODES.contains(&cc) {
            errs.push("Currency code is not included in the list".into());
        }
    }
    errs
}

async fn scoped_portfolio(
    db: &crate::db::DbPool,
    user_id: &str,
    id: &str,
) -> AppResult<Option<PortfolioRow>> {
    let row: Option<PortfolioRow> = query_as(
        "SELECT id, name, goal, risk_tolerance, currency_code, target_allocation, current_allocation, created_at FROM portfolios WHERE id = ? AND user_id = ?"
    )
    .bind(id)
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;
    Ok(row)
}

pub async fn portfolios_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let rows: Vec<PortfolioRow> = query_as(
        "SELECT id, name, goal, risk_tolerance, currency_code, target_allocation, current_allocation, created_at FROM portfolios WHERE user_id = ? ORDER BY created_at DESC"
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let mut out = Vec::new();
    for p in rows {
        out.push(portfolio_json(db, &p).await?);
    }
    Ok(Response::from_json(&out)?)
}

pub async fn portfolios_show(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let row = scoped_portfolio(db, &user.id, &id).await?;
    let Some(p) = row else { return Err(AppError::NotFound("Record not found".into())); };
    Ok(Response::from_json(&portfolio_json(db, &p).await?)?)
}

pub async fn portfolios_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let source = body.get("portfolio").cloned().unwrap_or(body);

    let name = source.get("name").and_then(|v| v.as_str()).map(|s| s.trim()).filter(|s| !s.is_empty());
    let risk_tolerance = source.get("risk_tolerance").and_then(|v| v.as_f64());
    let goal = source.get("goal").and_then(|v| v.as_str());
    let currency_code = source.get("currency_code").and_then(|v| v.as_str()).unwrap_or("INR");

    let errs = validate_portfolio(name, risk_tolerance, goal, Some(currency_code));
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let now = now_iso();
    let id = random_uuid();

    query(
        "INSERT INTO portfolios (id, name, goal, risk_tolerance, currency_code, target_allocation,
         current_allocation, created_at, updated_at, user_id)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
    )
    .bind(&id)
    .bind(name.unwrap())
    .bind(goal)
    .bind(risk_tolerance)
    .bind(currency_code)
    .bind(source.get("target_allocation").and_then(|v| serde_json::to_string(v).ok()))
    .bind(source.get("current_allocation").and_then(|v| serde_json::to_string(v).ok()))
    .bind(&now)
    .bind(&now)
    .bind(user_id)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    let p = scoped_portfolio(db, user_id, &id).await?.unwrap();
    Ok(Response::from_json(&portfolio_json(db, &p).await?)?.with_status(201))
}

async fn update_portfolio_inner(
    db: &crate::db::DbPool,
    user_id: &str,
    id: &str,
    source: serde_json::Value,
) -> AppResult<PortfolioRow> {
    let existing = scoped_portfolio(db, user_id, id).await?;
    let Some(p) = existing else { return Err(AppError::NotFound("Record not found".into())); };

    let name = source.get("name").and_then(|v| v.as_str()).map(|s| s.trim()).filter(|s| !s.is_empty()).or_else(|| Some(p.name.as_str()));
    let risk_tolerance = source.get("risk_tolerance").and_then(|v| v.as_f64()).or(p.risk_tolerance);
    let goal = source.get("goal").and_then(|v| v.as_str()).map(|s| s.to_string()).or_else(|| p.goal.clone());
    let currency_code = source.get("currency_code").and_then(|v| v.as_str()).map(|s| s.to_string()).or_else(|| Some(p.currency_code.clone()));

    let errs = validate_portfolio(name, risk_tolerance, goal.as_deref(), currency_code.as_deref());
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let mut sets = Vec::new();
    let mut values: Vec<String> = Vec::new();

    if source.get("name").is_some() { sets.push("name = ?"); values.push(name.unwrap().to_string()); }
    if source.get("risk_tolerance").is_some() { sets.push("risk_tolerance = ?"); values.push(risk_tolerance.unwrap().to_string()); }
    if source.get("goal").is_some() { sets.push("goal = ?"); values.push(goal.unwrap()); }
    if source.get("currency_code").is_some() { sets.push("currency_code = ?"); values.push(currency_code.unwrap()); }
    if source.get("target_allocation").is_some() {
        sets.push("target_allocation = ?");
        values.push(source.get("target_allocation").and_then(|v| serde_json::to_string(v).ok()).unwrap_or_default());
    }
    if source.get("current_allocation").is_some() {
        sets.push("current_allocation = ?");
        values.push(source.get("current_allocation").and_then(|v| serde_json::to_string(v).ok()).unwrap_or_default());
    }

    if !sets.is_empty() {
        sets.push("updated_at = ?");
        values.push(now_iso());
        let sql = format!("UPDATE portfolios SET {} WHERE id = ?", sets.join(", "));
        let mut q = query(&sql);
        for v in &values { q = q.bind(v); }
        q = q.bind(&p.id);
        q.execute(db).await.map_err(AppError::Database)?;
    }

    scoped_portfolio(db, &p.id, &p.id).await?.ok_or(AppError::NotFound("Record not found".into()))
}

pub async fn portfolios_update(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let source = body.get("portfolio").cloned().unwrap_or(body);

    let p = update_portfolio_inner(db, &user.id, &id, source).await?;
    Ok(Response::from_json(&portfolio_json(db, &p).await?)?)
}

pub async fn portfolios_delete(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let result = query("DELETE FROM portfolios WHERE id = ? AND user_id = ?")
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

pub async fn portfolios_rebalance(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let p = scoped_portfolio(db, &user.id, &id).await?;
    let Some(p) = p else { return Err(AppError::NotFound("Record not found".into())); };

    let invs: Vec<InvRow> = query_as(
        "SELECT symbol, shares, buy_price, current_price, dividend_yield, investment_type, instrument_sub_type, rebalance_settings, sector FROM investments WHERE portfolio_id = ? ORDER BY rowid"
    )
    .bind(&id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let stocks: Vec<_> = invs.into_iter().filter(|i| matches!(i.investment_type.as_deref(), Some("stock") | Some("etf"))).collect();
    if stocks.is_empty() {
        return Ok(Response::from_json(&serde_json::json!({ "message": "No stock or ETF investments to rebalance" }))?);
    }

    let assets: Vec<_> = stocks.into_iter().map(|i| {
        let expected_return = (n(i.dividend_yield) / 100.0).max(0.10);
        serde_json::json!({
            "symbol": i.symbol,
            "expected_return": expected_return,
            "volatility": 0.20,
        })
    }).collect();

    let result = optimize_allocation(assets, n(p.risk_tolerance));
    Ok(Response::from_json(&result)?)
}

fn optimize_allocation(
    assets: Vec<serde_json::Value>,
    risk_tolerance: f64,
) -> serde_json::Value {
    if assets.len() < 2 {
        let weight = round4(1.0 / assets.len() as f64);
        return serde_json::json!({
            "optimal_weights": assets.iter().map(|a| serde_json::json!({ "asset": a["symbol"], "weight": weight })).collect::<Vec<_>>()
        });
    }
    let cost = |a: &serde_json::Value| {
        n(a["expected_return"].as_f64()) * (1.0 - risk_tolerance) + n(a["volatility"].as_f64()) * risk_tolerance
    };
    let total: f64 = assets.iter().map(cost).sum();
    let optimal_weights: Vec<_> = assets.iter().map(|a| {
        serde_json::json!({ "asset": a["symbol"], "weight": round4(cost(a) / total) })
    }).collect();
    let asset_of = |asset: &str| assets.iter().find(|a| a["symbol"] == asset).unwrap();
    let total_weight: f64 = optimal_weights.iter().map(|w| w["weight"].as_f64().unwrap_or(0.0)).sum();
    let expected_return = optimal_weights.iter().map(|w| w["weight"].as_f64().unwrap_or(0.0) * n(asset_of(w["asset"].as_str().unwrap())["expected_return"].as_f64())).sum::<f64>() / total_weight;
    let variance: f64 = optimal_weights.iter().map(|w| {
        let w_val = w["weight"].as_f64().unwrap_or(0.0);
        let vol = n(asset_of(w["asset"].as_str().unwrap())["volatility"].as_f64());
        w_val * w_val * vol * vol
    }).sum();
    let volatility = round4(variance.sqrt());
    let sharpe = round2((expected_return - 0.05) / volatility);
    serde_json::json!({
        "optimal_weights": optimal_weights,
        "expected_return": expected_return,
        "volatility": volatility,
        "sharpe_ratio": sharpe,
    })
}

pub async fn portfolios_rebalance_v2(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let p = scoped_portfolio(db, &user.id, &id).await?;
    let Some(p) = p else { return Err(AppError::NotFound("Record not found".into())); };

    let body: serde_json::Value = req.json().await?;
    let patch = body.get("rebalance_config");

    let existing: Option<ConfigRow> = query_as("SELECT * FROM rebalance_configs WHERE portfolio_id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    let config = config_candidate(existing, patch.unwrap_or(&serde_json::json!({})));
    let errs = validate_config(&config);
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }
    let config = save_config(db, &id, &config).await?;

    let invs: Vec<InvRow> = query_as(
        "SELECT * FROM investments WHERE portfolio_id = ? AND current_price IS NOT NULL AND current_price != 0 AND shares IS NOT NULL AND shares != 0 ORDER BY rowid"
    )
    .bind(&id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    if invs.is_empty() {
        return Ok(Response::from_json(&serde_json::json!({ "rows": [], "summary": {}, "warnings": ["No priced holdings found"] }))?);
    }

    let holdings: Vec<_> = invs.into_iter().map(|i| to_holding_position(&i)).collect();
    Ok(Response::from_json(&serde_json::json!({
        "config": to_engine_config(&config),
        "holdings": holdings,
        "warnings": [],
    }))?)
}

pub async fn portfolios_rebalance_config(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let p = scoped_portfolio(db, &user.id, &id).await?;
    let Some(_) = p else { return Err(AppError::NotFound("Record not found".into())); };

    let existing: Option<ConfigRow> = query_as("SELECT * FROM rebalance_configs WHERE portfolio_id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    let config = existing.unwrap_or_else(config_defaults);
    Ok(Response::from_json(&to_engine_config(&config))?)
}

pub async fn portfolios_rebalance_config_update(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let p = scoped_portfolio(db, &user.id, &id).await?;
    let Some(_) = p else { return Err(AppError::NotFound("Record not found".into())); };

    let body: serde_json::Value = req.json().await?;
    let patch = body.get("rebalance_config");

    if patch.is_none() || !patch.unwrap().is_object() {
        return Err(AppError::ValidationFailed(vec!["param is missing or the value is empty: rebalance_config".into()]));
    }

    let existing: Option<ConfigRow> = query_as("SELECT * FROM rebalance_configs WHERE portfolio_id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    let candidate = config_candidate(existing, patch.unwrap());
    let errs = validate_config(&candidate);
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let config = save_config(db, &id, &candidate).await?;
    Ok(Response::from_json(&to_engine_config(&config))?)
}