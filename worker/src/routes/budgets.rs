//! Budgets routes — CRUD + overview with spent/remaining/usage_pct/on_track.
//! Ported from worker/src/api/budgets.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::random_uuid;
use crate::util::{num, round1, now_iso, today_iso, add_months_clamped, CURRENCY_CODES};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};
use chrono::{Datelike, NaiveDate};

#[derive(Serialize, Deserialize)]
pub struct BudgetResponse {
    pub id: String,
    pub budget_category_id: String,
    pub category_name: String,
    pub monthly_limit: f64,
    pub currency_code: String,
    pub period: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_track: Option<bool>,
}

#[derive(Deserialize, Default)]
struct CreateBudgetBody {
    budget_category_id: Option<String>,
    monthly_limit: Option<serde_json::Value>,
    currency_code: Option<String>,
    period: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
    notes: Option<String>,
    household_id: Option<String>,
}

#[derive(Deserialize, Default)]
struct UpdateBudgetBody {
    budget_category_id: Option<String>,
    monthly_limit: Option<serde_json::Value>,
    currency_code: Option<String>,
    period: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
    notes: Option<String>,
    household_id: Option<String>,
}

#[derive(sqlx::FromRow)]
struct BudgetRow {
    id: String,
    budget_category_id: String,
    monthly_limit: Option<f64>,
    currency_code: Option<String>,
    period: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
    notes: Option<String>,
    household_id: Option<String>,
    created_at: String,
    updated_at: String,
    user_id: String,
}

const PERIODS: &[&str] = &["weekly", "monthly", "quarterly", "yearly"];
const PERMITTED: &[&str] = &[
    "budget_category_id", "monthly_limit", "currency_code", "period",
    "start_date", "end_date", "notes", "household_id"
];

fn period_limit(period: Option<&str>, monthly_limit: f64) -> Option<f64> {
    match period {
        Some("weekly") => Some(monthly_limit / 4.0),
        Some("monthly") => Some(monthly_limit),
        Some("quarterly") => Some(monthly_limit * 3.0),
        Some("yearly") => Some(monthly_limit * 12.0),
        _ => None,
    }
}

fn period_start(today: &str, period: Option<&str>) -> String {
    let parts: Vec<&str> = today.split('-').collect();
    let y = parts[0].parse::<i32>().unwrap_or(0);
    let m = parts[1].parse::<u32>().unwrap_or(1);
    let d = parts[2].parse::<u32>().unwrap_or(1);

    match period {
        Some("weekly") => {
            // beginning_of_week = Monday
            let date = NaiveDate::from_ymd_opt(y, m, d).unwrap_or_else(|| chrono::Utc::now().date_naive());
            let dow = (date.weekday().num_days_from_monday()) as i32;
            let nd = d as i32 - dow;
            if nd < 1 {
                let mut nm = m as i32 - 1;
                let mut ny = y;
                if nm < 1 {
                    nm = 12;
                    ny -= 1;
                }
                let last_day = NaiveDate::from_ymd_opt(ny, (nm + 1) as u32, 1)
                    .or_else(|| NaiveDate::from_ymd_opt(ny + 1, 1, 1))
                    .map(|d| d - chrono::Duration::days(1))
                    .map(|d| d.day())
                    .unwrap_or(28) as i32;
                let nd_adj = last_day + nd;
                format!("{:04}-{:02}-{:02}", ny, nm, nd_adj)
            } else {
                format!("{:04}-{:02}-{:02}", y, m, nd)
            }
        }
        Some("monthly") => format!("{:04}-{:02}-01", y, m),
        Some("quarterly") => {
            let qm = ((m - 1) / 3) * 3 + 1;
            format!("{:04}-{:02}-01", y, qm)
        }
        Some("yearly") => format!("{:04}-01-01", y),
        _ => today.to_string(),
    }
}

async fn spent_this_period(
    db: &crate::db::DbPool,
    user_id: &str,
    cat_id: &str,
    period: Option<&str>,
    today: &str,
) -> f64 {
    let start = period_start(today, period);
    let row: Option<(Option<f64>,)> = query_as(
        "SELECT SUM(amount) AS t FROM transactions WHERE user_id = ? AND budget_category_id = ? AND transaction_date >= ? AND transaction_date <= ?"
    )
    .bind(user_id)
    .bind(cat_id)
    .bind(&start)
    .bind(today)
    .fetch_optional(db)
    .await
    .unwrap_or(None);
    num(row.and_then(|r| r.0))
}

fn on_track_check(period: Option<&str>, limit: Option<f64>, spent: f64, today: &str, usage_pct: f64) -> bool {
    let limit = match limit {
        Some(l) if l > 0.0 => l,
        _ => return true,
    };

    let parts: Vec<&str> = today.split('-').collect();
    let y = parts[0].parse::<i32>().unwrap_or(0);
    let m = parts[1].parse::<u32>().unwrap_or(1);
    let d = parts[2].parse::<u32>().unwrap_or(1);

    let expected_pct = match period {
        Some("weekly") => {
            let dow = NaiveDate::from_ymd_opt(y, m, d)
                .map(|d| d.weekday().num_days_from_monday() as f64)
                .unwrap_or(0.0);
            (dow / 7.0) * 100.0
        }
        Some("monthly") => {
            let days_in_month = NaiveDate::from_ymd_opt(y, m + 1, 1)
                .or_else(|| NaiveDate::from_ymd_opt(y + 1, 1, 1))
                .map(|d| d - chrono::Duration::days(1))
                .map(|d| d.day() as f64)
                .unwrap_or(30.0);
            (d as f64 / days_in_month) * 100.0
        }
        Some("quarterly") => {
            let qm = ((m - 1) / 3) * 3 + 1;
            let q_start = NaiveDate::from_ymd_opt(y, qm, 1).unwrap_or_else(|| chrono::Utc::now().date_naive());
            let q_end = NaiveDate::from_ymd_opt(y, qm + 2, 1)
                .or_else(|| NaiveDate::from_ymd_opt(y + 1, 1, 1))
                .map(|d| d - chrono::Duration::days(1))
                .unwrap_or_else(|| chrono::Utc::now().date_naive());
            let days_in = (q_end - q_start).num_days() as f64 + 1.0;
            let today_date = NaiveDate::from_ymd_opt(y, m, d).unwrap_or_else(|| chrono::Utc::now().date_naive());
            let days_passed = (today_date - q_start).num_days() as f64;
            (days_passed / days_in) * 100.0
        }
        Some("yearly") => {
            let is_leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
            let day_of_year = NaiveDate::from_ymd_opt(y, m, d)
                .map(|d| d.ordinal() as f64)
                .unwrap_or(1.0);
            let days_in_year = if is_leap { 366.0 } else { 365.0 };
            (day_of_year / days_in_year) * 100.0
        }
        _ => 100.0,
    };

    usage_pct <= expected_pct * 1.2
}

fn budget_json_base(b: BudgetRow) -> serde_json::Value {
    serde_json::json!({
        "id": b.id,
        "budget_category_id": b.budget_category_id,
        "category_name": b.budget_category_id,
        "monthly_limit": num(b.monthly_limit),
        "currency_code": b.currency_code.unwrap_or_else(|| "INR".to_string()),
        "period": b.period,
        "start_date": b.start_date,
        "end_date": b.end_date,
        "created_at": b.created_at,
    })
}

async fn budget_detail(
    db: &crate::db::DbPool,
    user_id: &str,
    b: BudgetRow,
) -> BudgetResponse {
    let today = today_iso();
    let limit = period_limit(b.period.as_deref(), num(b.monthly_limit));
    let spent = spent_this_period(db, user_id, &b.budget_category_id, b.period.as_deref(), &today).await;
    let remaining = limit.map(|l| l - spent).unwrap_or(0.0);
    let usage_pct = if let Some(l) = limit {
        if l > 0.0 {
            round1((spent / l) * 100.0).min(100.0)
        } else { 0.0 }
    } else { 0.0 };
    let on_track = on_track_check(b.period.as_deref(), limit, spent, &today, usage_pct);

    let mut base: BudgetResponse = serde_json::from_value(budget_json_base(b)).unwrap();
    base.spent = Some(spent);
    base.remaining = Some(remaining);
    base.usage_pct = Some(usage_pct);
    base.on_track = Some(on_track);
    base
}

pub async fn budgets_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let rows: Vec<BudgetRow> = query_as::<_, BudgetRow>(
        "SELECT * FROM budgets WHERE user_id = ? ORDER BY created_at DESC"
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let budgets: Vec<serde_json::Value> = rows.into_iter().map(budget_json_base).collect();
    Ok(Response::from_json(&budgets)?)
}

pub async fn budgets_overview(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let rows: Vec<BudgetRow> = query_as::<_, BudgetRow>(
        "SELECT * FROM budgets WHERE user_id = ? ORDER BY created_at DESC"
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let mut details = Vec::new();
    for b in rows {
        details.push(budget_detail(db, user_id, b).await);
    }
    Ok(Response::from_json(&details)?)
}

pub async fn budgets_show(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let row: Option<BudgetRow> = query_as::<_, BudgetRow>(
        "SELECT * FROM budgets WHERE id = ? AND user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(b) = row else { return Err(AppError::NotFound("Record not found".into())); };
    Ok(Response::from_json(&budget_json_base(b))?)
}

pub async fn budgets_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;

    let monthly_limit = body.get("monthly_limit").and_then(|v| v.as_f64());
    if monthly_limit.is_none() || monthly_limit.unwrap() <= 0.0 {
        return Err(AppError::ValidationFailed(vec!["Monthly limit must be greater than 0".into()]));
    }

    let period = body.get("period").and_then(|v| v.as_str());
    if period.is_none() || !PERIODS.contains(&period.unwrap()) {
        return Err(AppError::ValidationFailed(vec!["Period is not included in the list".into()]));
    }

    let now = now_iso();
    let id = random_uuid();

    let mut sets = Vec::new();
    let mut values: Vec<Option<String>> = [id.clone(), user_id.clone(), now.clone(), now.clone()].into_iter().map(Some).collect();

    for key in PERMITTED {
        if let Some(v) = body.get(key) {
            if v.is_null() {
                sets.push(key.to_string());
                values.push(None);
            } else if *key == "monthly_limit" {
                sets.push(key.to_string());
                values.push(Some(crate::util::require_num(v, key)?));
            } else {
                sets.push(key.to_string());
                values.push(Some(crate::util::require_str(v, key)?));
            }
        }
    }

    let sql = if sets.is_empty() {
        "INSERT INTO budgets (id, user_id, created_at, updated_at) VALUES (?, ?, ?, ?)".to_string()
    } else {
        format!(
            "INSERT INTO budgets (id, user_id, created_at, updated_at, {}) VALUES (?, ?, ?, ?, {})",
            sets.join(", "),
            sets.iter().map(|_| "?").collect::<Vec<_>>().join(", ")
        )
    };

    let mut q = query(&sql);
    for v in &values {
        q = q.bind(v);
    }
    q.execute(db).await.map_err(AppError::Database)?;

    let row: Option<BudgetRow> = query_as::<_, BudgetRow>("SELECT * FROM budgets WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&budget_json_base(row.unwrap()))?.with_status(201))
}

async fn update_budget_inner(
    db: &crate::db::DbPool,
    user_id: &str,
    id: &str,
    body: serde_json::Value,
) -> AppResult<BudgetRow> {
    let existing: Option<BudgetRow> = query_as::<_, BudgetRow>(
        "SELECT * FROM budgets WHERE id = ? AND user_id = ?"
    )
    .bind(id)
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(existing) = existing else { return Err(AppError::NotFound("Record not found".into())); };

    let mut sets = Vec::new();
    let mut values: Vec<Option<String>> = Vec::new();

    for key in PERMITTED {
        if let Some(v) = body.get(key) {
            if v.is_null() {
                sets.push(format!("{} = NULL", key));
            } else if *key == "monthly_limit" {
                sets.push(format!("{} = ?", key));
                values.push(Some(crate::util::require_num(v, key)?));
            } else {
                sets.push(format!("{} = ?", key));
                values.push(Some(crate::util::require_str(v, key)?));
            }
        }
    }

    if !sets.is_empty() {
        sets.push("updated_at = ?".to_string());
        values.push(Some(now_iso()));

        let sql = format!("UPDATE budgets SET {} WHERE id = ?", sets.join(", "));
        let mut q = query(&sql);
        for v in &values {
            q = q.bind(v);
        }
        q = q.bind(id);
        q.execute(db).await.map_err(AppError::Database)?;
    }

    let row: Option<BudgetRow> = query_as::<_, BudgetRow>("SELECT * FROM budgets WHERE id = ?")
        .bind(id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    Ok(row.unwrap())
}

pub async fn budgets_update(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let row = update_budget_inner(db, &user.id, &id, body).await?;
    Ok(Response::from_json(&budget_json_base(row))?)
}

pub async fn budgets_delete(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let row: Option<BudgetRow> = query_as::<_, BudgetRow>(
        "SELECT * FROM budgets WHERE id = ? AND user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(_) = row else { return Err(AppError::NotFound("Record not found".into())); };

    query("DELETE FROM budgets WHERE id = ?")
        .bind(&id)
        .execute(db)
        .await
        .map_err(AppError::Database)?;

    let response = Response::empty()?.with_status(204);
    Ok(response)
}