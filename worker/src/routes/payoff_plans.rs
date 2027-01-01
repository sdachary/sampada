//! PayoffPlans routes — index, show, create, update, destroy.
//! Ported from worker/src/api/payoff_plans.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::{random_uuid, cast_decimal};
use crate::util::{now_iso, today_iso, add_months_clamped, avalanche_plan, PayoffDebt, AvalancheOptions, AvalancheResult, CURRENCY_CODES, round2};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};
use std::collections::{HashMap, HashSet};

#[derive(Serialize)]
pub struct PayoffPlanResponse {
    pub id: String,
    pub name: Option<String>,
    pub strategy: String,
    pub extra_payment: Option<f64>,
    pub months_saved: Option<i64>,
    pub debt_free_date: Option<String>,
    pub total_interest_paid: Option<f64>,
    pub total_interest_saved: Option<f64>,
    pub schedule: Option<serde_json::Value>,
    pub debts: Vec<PayoffPlanDebt>,
    pub currency_code: String,
    pub created_at: String,
}

#[derive(Serialize)]
pub struct PayoffPlanDebt {
    pub id: String,
    pub name: String,
    pub amount: f64,
    pub interest_rate: Option<f64>,
    pub emi_amount: Option<f64>,
}

#[derive(Deserialize, Default)]
struct CreatePayoffPlanBody {
    name: Option<serde_json::Value>,
    strategy: Option<String>,
    extra_payment: Option<serde_json::Value>,
    debt_ids: Option<Vec<String>>,
}

#[derive(Deserialize, Default)]
struct UpdatePayoffPlanBody {
    name: Option<serde_json::Value>,
    strategy: Option<serde_json::Value>,
    extra_payment: Option<serde_json::Value>,
    debt_ids: Option<Vec<String>>,
}

#[derive(sqlx::FromRow)]
struct PlanRow {
    id: String,
    name: Option<String>,
    strategy: String,
    extra_payment: Option<f64>,
    months_saved: Option<i64>,
    debt_free_date: Option<String>,
    total_interest_paid: Option<f64>,
    total_interest_saved: Option<f64>,
    schedule: Option<String>,
    currency_code: String,
    created_at: String,
    updated_at: String,
    user_id: String,
}

#[derive(sqlx::FromRow)]
struct PlanDebtRow {
    id: String,
    name: String,
    amount: f64,
    interest_rate: Option<f64>,
    emi_amount: Option<f64>,
}

fn plan_json(plan: PlanRow, debts: Vec<PlanDebtRow>) -> PayoffPlanResponse {
    let schedule = plan.schedule.as_ref().and_then(|s| serde_json::from_str(s).ok());
    PayoffPlanResponse {
        id: plan.id,
        name: plan.name,
        strategy: plan.strategy,
        extra_payment: plan.extra_payment,
        months_saved: plan.months_saved,
        debt_free_date: plan.debt_free_date,
        total_interest_paid: plan.total_interest_paid,
        total_interest_saved: plan.total_interest_saved,
        schedule,
        debts: debts.into_iter().map(|d| PayoffPlanDebt {
            id: d.id,
            name: d.name,
            amount: d.amount,
            interest_rate: d.interest_rate,
            emi_amount: d.emi_amount,
        }).collect(),
        currency_code: plan.currency_code,
        created_at: plan.created_at,
    }
}

async fn plan_debts(db: &crate::db::DbPool, plan_id: &str) -> AppResult<Vec<PlanDebtRow>> {
    let rows: Vec<PlanDebtRow> = query_as::<_, PlanDebtRow>(
        "SELECT d.id, d.name, d.amount, d.interest_rate, d.emi_amount
         FROM debts d JOIN debt_payoff_debts j ON j.debt_id = d.id
         WHERE j.debt_payoff_id = ? ORDER BY j.rowid"
    )
    .bind(plan_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;
    Ok(rows)
}

fn validate_plan(strategy: Option<&str>) -> Vec<String> {
    let mut errs = Vec::new();
    let strategy = strategy.unwrap_or("").trim();
    if strategy.is_empty() {
        errs.push("Strategy can't be blank".into());
    }
    if !["avalanche", "snowball"].contains(&strategy) {
        errs.push("Strategy is not included in the list".into());
    }
    errs
}

async fn calculate_and_save(
    db: &crate::db::DbPool,
    plan_id: &str,
    extra_payment: Option<f64>,
    strategy: &str,
) -> AppResult<AvalancheResult> {
    let debts: Vec<PlanDebtRow> = query_as::<_, PlanDebtRow>(
        "SELECT d.id, d.name, d.amount, d.interest_rate, d.emi_amount
         FROM debts d JOIN debt_payoff_debts j ON j.debt_id = d.id
         WHERE j.debt_payoff_id = ? ORDER BY j.rowid"
    )
    .bind(plan_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    if debts.is_empty() {
        return Ok(AvalancheResult {
            months: 0,
            total_interest: 0.0,
            schedule: Vec::new(),
        });
    }

    let debts_data: Vec<PayoffDebt> = debts.into_iter().map(|d| PayoffDebt {
        id: d.id,
        balance: d.amount,
        interest_rate: d.interest_rate.unwrap_or(0.0),
        min_payment: d.emi_amount.unwrap_or(0.0),
    }).collect();

    let strategy = if strategy == "snowball" { "snowball".to_string() } else { "avalanche".to_string() };
    let extra = extra_payment.unwrap_or(0.0);

    let result = avalanche_plan(debts_data.clone(), AvalancheOptions {
        extra_payment: extra,
        strategy: strategy.clone(),
        ..Default::default()
    });

    let baseline = avalanche_plan(debts_data, AvalancheOptions {
        extra_payment: 0.0,
        strategy,
        ..Default::default()
    });

    let months_saved = (baseline.months - result.months).max(0);
    let debt_free_date = add_months_clamped(&today_iso(), result.months);
    let interest_paid = result.total_interest;
    let interest_saved = (baseline.total_interest - result.total_interest).max(0.0);

    let schedule_json = serde_json::to_string(&result.schedule).map_err(AppError::Serialization)?;

    query(
        "UPDATE debt_payoffs SET months_saved = ?, debt_free_date = ?, total_interest_paid = ?,
         total_interest_saved = ?, schedule = ? WHERE id = ?"
    )
    .bind(months_saved)
    .bind(&debt_free_date)
    .bind(interest_paid)
    .bind(interest_saved)
    .bind(&schedule_json)
    .bind(plan_id)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    Ok(result)
}

async fn replace_debt_ids(
    db: &crate::db::DbPool,
    plan_id: &str,
    user_id: &str,
    debt_ids: Vec<String>,
) -> AppResult<()> {
    if debt_ids.is_empty() {
        query("DELETE FROM debt_payoff_debts WHERE debt_payoff_id = ?")
            .bind(plan_id)
            .execute(db)
            .await
            .map_err(AppError::Database)?;
        return Ok(());
    }

    let placeholders = debt_ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!("SELECT id FROM debts WHERE user_id = ? AND id IN ({})", placeholders);
    let mut q = query_as::<_, (String,)>(&sql);
    q = q.bind(user_id);
    for id in &debt_ids {
        q = q.bind(id.as_str());
    }
    let owned: Vec<(String,)> = q.fetch_all(db).await.map_err(AppError::Database)?;
    let owned_set: HashSet<String> = owned.into_iter().map(|r| r.0).collect();

    let existing: Vec<(String,)> = query_as(
        "SELECT debt_id FROM debt_payoff_debts WHERE debt_payoff_id = ?"
    )
    .bind(plan_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;
    let existing_set: HashSet<String> = existing.into_iter().map(|r| r.0).collect();

    for id in &existing_set {
        if !owned_set.contains(id) {
            query("DELETE FROM debt_payoff_debts WHERE debt_payoff_id = ? AND debt_id = ?")
                .bind(plan_id)
                .bind(id)
                .execute(db)
                .await
                .map_err(AppError::Database)?;
        }
    }

    for id in debt_ids {
        if owned_set.contains(&id) && !existing_set.contains(&id) {
            query(
                "INSERT INTO debt_payoff_debts (id, debt_id, debt_payoff_id) VALUES (?, ?, ?)"
            )
            .bind(random_uuid())
            .bind(id)
            .bind(plan_id)
            .execute(db)
            .await
            .map_err(AppError::Database)?;
        }
    }

    Ok(())
}

pub async fn payoff_plans_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let rows: Vec<PlanRow> = query_as::<_, PlanRow>(
        "SELECT * FROM debt_payoffs WHERE user_id = ? ORDER BY created_at DESC"
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let mut plans = Vec::new();
    for p in rows {
        let debts = plan_debts(db, &p.id).await?;
        plans.push(plan_json(p, debts));
    }
    Ok(Response::from_json(&plans)?)
}

pub async fn payoff_plans_show(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let row: Option<PlanRow> = query_as::<_, PlanRow>(
        "SELECT * FROM debt_payoffs WHERE id = ? AND user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(p) = row else { return Err(AppError::NotFound("Record not found".into())); };
    let debts = plan_debts(db, &id).await?;
    Ok(Response::from_json(&plan_json(p, debts))?)
}

pub async fn payoff_plans_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let source = body.get("debt_payoff").cloned().unwrap_or(body);

    let errs = validate_plan(source.get("strategy").and_then(|v| v.as_str()));
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let now = now_iso();
    let id = random_uuid();

    let extra = source.get("extra_payment");
    let extra_num = match extra {
        Some(v) if !v.is_null() && v.as_str().map(|s| !s.is_empty()).unwrap_or(true) => {
            v.as_f64()
        }
        _ => None,
    };

    query(
        "INSERT INTO debt_payoffs (id, name, strategy, extra_payment, currency_code, created_at, updated_at, user_id)
         VALUES (?, ?, ?, ?, 'INR', ?, ?, ?)"
    )
    .bind(&id)
    .bind(source.get("name").and_then(|v| v.as_str()).filter(|s| !s.is_empty()))
    .bind(source.get("strategy").and_then(|v| v.as_str()).unwrap_or(""))
    .bind(extra_num.filter(|&n| n.is_finite()))
    .bind(&now)
    .bind(&now)
    .bind(user_id)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    if let Some(debt_ids) = source.get("debt_ids").and_then(|v| v.as_array()) {
        let ids: Vec<String> = debt_ids.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect();
        replace_debt_ids(db, &id, user_id, ids).await?;
    }

    let row: Option<PlanRow> = query_as::<_, PlanRow>("SELECT * FROM debt_payoffs WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    let Some(p) = row else { return Err(AppError::NotFound("Record not found".into())); };
    let debts = plan_debts(db, &id).await?;
    let _ = calculate_and_save(db, &id, p.extra_payment, &p.strategy).await?;
    let fresh: Option<PlanRow> = query_as::<_, PlanRow>("SELECT * FROM debt_payoffs WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;
    let debts_fresh = plan_debts(db, &id).await?;
    Ok(Response::from_json(&plan_json(fresh.unwrap(), debts_fresh))?.with_status(201))
}

pub async fn payoff_plans_update(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let existing: Option<PlanRow> = query_as::<_, PlanRow>(
        "SELECT * FROM debt_payoffs WHERE id = ? AND user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(existing) = existing else { return Err(AppError::NotFound("Record not found".into())); };

    let body: serde_json::Value = req.json().await?;
    let source = body.get("debt_payoff").cloned().unwrap_or(body);

    let strategy_for_validation = source.get("strategy").and_then(|v| v.as_str()).or(Some(existing.strategy.as_str()));
    let errs = validate_plan(strategy_for_validation);
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let mut sets = Vec::new();
    let mut values: Vec<Option<String>> = Vec::new();

    if let Some(v) = source.get("name") {
        sets.push("name = ?".to_string());
        values.push(Some(v.as_str().filter(|s| !s.is_empty()).unwrap_or("").to_string()));
    }
    if let Some(v) = source.get("strategy") {
        sets.push("strategy = ?".to_string());
        values.push(Some(crate::util::require_str(v, "strategy")?));
    }
    if source.get("extra_payment").is_some() {
        let extra = source.get("extra_payment").unwrap();
        let n = if extra.is_null() || extra.as_str().map(|s| s.is_empty()).unwrap_or(false) {
            None
        } else {
            extra.as_f64().filter(|&n| n.is_finite())
        };
        sets.push("extra_payment = ?".to_string());
        values.push(n.map(|n| n.to_string()));
    }

    if !sets.is_empty() {
        sets.push("updated_at = ?".to_string());
        values.push(Some(now_iso()));

        let sql = format!("UPDATE debt_payoffs SET {} WHERE id = ?", sets.join(", "));
        let mut q = query(&sql);
        for v in &values {
            q = q.bind(v);
        }
        q = q.bind(&id);
        q.execute(db).await.map_err(AppError::Database)?;
    }

    if let Some(debt_ids) = source.get("debt_ids").and_then(|v| v.as_array()) {
        let ids: Vec<String> = debt_ids.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect();
        replace_debt_ids(db, &id, &user.id, ids).await?;
    }

    let fresh: Option<PlanRow> = query_as::<_, PlanRow>("SELECT * FROM debt_payoffs WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    let Some(fresh) = fresh else { return Err(AppError::NotFound("Record not found".into())); };
    let debts = plan_debts(db, &id).await?;
    let _ = calculate_and_save(db, &id, fresh.extra_payment, &fresh.strategy).await?;
    let updated: Option<PlanRow> = query_as::<_, PlanRow>("SELECT * FROM debt_payoffs WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;
    let debts_updated = plan_debts(db, &id).await?;
    Ok(Response::from_json(&plan_json(updated.unwrap(), debts_updated))?)
}

pub async fn payoff_plans_delete(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let result = query("DELETE FROM debt_payoffs WHERE id = ? AND user_id = ?")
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