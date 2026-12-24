//! Onboarding routes — snapshot, complete.
//! Ported from worker/src/api/onboarding.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::util::{now_iso, num, symbol_for};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};

#[derive(Serialize)]
pub struct OnboardingSnapshotResponse {
    pub money_in: f64,
    pub money_out: f64,
    pub total_owed: f64,
    pub monthly_income: f64,
    pub monthly_emi: f64,
    pub checklist: Checklist,
    pub onboarded: bool,
    pub currency_symbol: &'static str,
}

#[derive(Serialize)]
pub struct Checklist {
    pub loans: bool,
    pub investments: bool,
    pub insurance: bool,
    pub budget: bool,
}

#[derive(Serialize)]
pub struct CompleteResponse {
    pub onboarded: bool,
}

pub async fn onboarding_snapshot(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let income_row: Option<(Option<f64>,)> = query_as(
        "SELECT SUM(amount) AS t FROM transactions WHERE user_id = ? AND transaction_type = 'income'"
    )
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let expenses_row: Option<(Option<f64>,)> = query_as(
        "SELECT SUM(amount) AS t FROM transactions WHERE user_id = ? AND transaction_type = 'expense'"
    )
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let debt_sum_row: Option<(Option<f64>,)> = query_as(
        "SELECT SUM(amount - paid_amount) AS t FROM debts WHERE user_id = ? AND status = 'active'"
    )
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let monthly_income_row: Option<(Option<f64>,)> = query_as(
        "SELECT COALESCE(SUM(amount), 0) AS t FROM transactions
         WHERE user_id = ? AND transaction_type = 'income'
           AND recurring = 1 AND recurring_frequency = 'monthly'"
    )
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let monthly_emi_row: Option<(Option<f64>,)> = query_as(
        "SELECT COALESCE(SUM(COALESCE(emi_amount, 0)), 0) AS t
         FROM debts WHERE user_id = ? AND status = 'active'"
    )
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let debts_count_row: Option<(Option<i64>,)> = query_as(
        "SELECT COUNT(*) AS n FROM debts WHERE user_id = ?"
    )
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let portfolios_count_row: Option<(Option<i64>,)> = query_as(
        "SELECT COUNT(*) AS n FROM portfolios WHERE user_id = ?"
    )
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let insurance_count_row: Option<(Option<i64>,)> = query_as(
        "SELECT COUNT(*) AS n FROM insurance_policies WHERE user_id = ?"
    )
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let budgets_count_row: Option<(Option<i64>,)> = query_as(
        "SELECT COUNT(*) AS n FROM budgets WHERE user_id = ?"
    )
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let money_in = num(income_row.and_then(|r| r.0));
    let money_out = num(expenses_row.and_then(|r| r.0));
    let total_owed = num(debt_sum_row.and_then(|r| r.0));

    let cc = user.currency.clone().unwrap_or_else(|| "INR".to_string());

    let response = OnboardingSnapshotResponse {
        money_in,
        money_out,
        total_owed,
        monthly_income: num(monthly_income_row.and_then(|r| r.0)),
        monthly_emi: num(monthly_emi_row.and_then(|r| r.0)),
        checklist: Checklist {
            loans: debts_count_row.and_then(|r| r.0).unwrap_or(0) > 0,
            investments: portfolios_count_row.and_then(|r| r.0).unwrap_or(0) > 0,
            insurance: insurance_count_row.and_then(|r| r.0).unwrap_or(0) > 0,
            budget: budgets_count_row.and_then(|r| r.0).unwrap_or(0) > 0,
        },
        onboarded: user.onboarded.unwrap_or(false),
        currency_symbol: symbol_for(Some(&cc)),
    };

    Ok(Response::from_json(&response)?)
}

pub async fn onboarding_complete(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let now = now_iso();

    query("UPDATE users SET onboarded = 1, updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(user_id)
        .execute(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&CompleteResponse { onboarded: true })?)
}