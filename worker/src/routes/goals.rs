//! Goals routes — index, show, create, update, destroy, monte_carlo, risk_comparison.
//! Ported from worker/src/api/goals.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::{random_uuid, cast_decimal};
use crate::util::{num, round2, now_iso, today_iso, symbol_for, CURRENCY_CODES};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};
use chrono::{Datelike, Utc};

const ALLOCATIONS: &[&str] = &["conservative", "moderate", "aggressive"];
const TOP_UP_FREQUENCIES: &[&str] = &["none", "monthly", "quarterly", "yearly"];

const PRESETS: &[(&str, (u8, u8, u8))] = &[
    ("conservative", (30, 50, 20)),
    ("moderate", (50, 30, 20)),
    ("aggressive", (70, 20, 10)),
];

fn preset_of(allocation: &str) -> (u8, u8, u8) {
    PRESETS.iter().find(|(k, _)| *k == allocation).map(|(_, v)| *v).unwrap_or((50, 30, 20))
}

fn top_up_monthly(top_up_amount: Option<f64>, top_up_frequency: Option<&str>) -> f64 {
    let amount = top_up_amount.unwrap_or(0.0);
    match top_up_frequency.unwrap_or("none") {
        "monthly" | "daily" => amount,
        "quarterly" => amount / 3.0,
        "yearly" => amount / 12.0,
        "weekly" => amount * 4.33,
        _ => 0.0,
    }
}

fn blended_cagr(preset: (u8, u8, u8), equity: f64, debt: f64, gold: f64) -> f64 {
    (preset.0 as f64 / 100.0 * equity)
        + (preset.1 as f64 / 100.0 * debt)
        + (preset.2 as f64 / 100.0 * gold)
}

fn projection_of(
    goal: &GoalRow,
    current_year: i32,
) -> (Vec<ProjectionPoint>, f64) {
    let monthly = num(goal.monthly_sip);
    let top_up = top_up_monthly(goal.top_up_amount, goal.top_up_frequency.as_deref());
    let target = num(goal.target_amount);
    let months = (goal.target_year - current_year) * 12;

    if months <= 0 {
        return (vec![ProjectionPoint {
            year: current_year,
            projected_corpus: 0.0,
            goal_target: target,
        }], 0.0);
    }

    let blended = blended_cagr(
        preset_of(&goal.allocation),
        num(goal.equity_growth),
        num(goal.debt_growth),
        num(goal.gold_growth),
    );
    let monthly_rate = (1.0 + blended / 100.0).powf(1.0 / 12.0) - 1.0;
    let mut corpus = 0.0;
    let mut points = Vec::new();

    for m in 1..=months {
        corpus += monthly + top_up;
        corpus *= (1.0 + monthly_rate);
        if m % 12 == 0 {
            let year_num = (m as f64 / 12.0).ceil() as i32;
            points.push(ProjectionPoint {
                year: current_year + year_num,
                projected_corpus: round2(corpus),
                goal_target: target,
            });
        }
    }

    let final_target_year = current_year + ((months as f64 / 12.0).ceil() as i32);
    if points.last().map(|p| p.year).unwrap_or(0) != final_target_year {
        points.push(ProjectionPoint {
            year: final_target_year,
            projected_corpus: round2(corpus),
            goal_target: target,
        });
    }

    (points, round2(corpus))
}

fn risk_comparison_of(goal: &GoalRow, current_year: i32) -> serde_json::Value {
    let monthly = num(goal.monthly_sip);
    let top_up = top_up_monthly(goal.top_up_amount, goal.top_up_frequency.as_deref());
    let months = (goal.target_year - current_year) * 12;
    let equity = num(goal.equity_growth);
    let debt = num(goal.debt_growth);
    let gold = num(goal.gold_growth);

    let mut results = serde_json::Map::new();

    for name in ALLOCATIONS {
        let preset = preset_of(name);
        let blended = blended_cagr(preset, equity, debt, gold);

        if months <= 0 {
            results.insert(name.to_string(), serde_json::json!({
                "points": [{ "year": current_year, "projected_corpus": 0 }],
                "final_corpus": 0,
                "blended_cagr": round2(blended),
                "equity_pct": preset.0, "debt_pct": preset.1, "gold_pct": preset.2,
            }));
            continue;
        }

        let monthly_rate = (1.0 + blended / 100.0).powf(1.0 / 12.0) - 1.0;
        let mut corpus = 0.0;
        let mut points = Vec::new();

        for m in 1..=months {
            corpus += monthly + top_up;
            corpus *= (1.0 + monthly_rate);
            if m % 12 == 0 {
                points.push(serde_json::json!({
                    "year": current_year + ((m as f64 / 12.0).ceil() as i32),
                    "projected_corpus": round2(corpus),
                }));
            }
        }

        results.insert(name.to_string(), serde_json::json!({
            "points": points,
            "final_corpus": round2(corpus),
            "blended_cagr": round2(blended),
            "equity_pct": preset.0, "debt_pct": preset.1, "gold_pct": preset.2,
        }));
    }

    serde_json::Value::Object(results)
}

fn goal_json(goal: GoalRow) -> GoalResponse {
    let current_year = Utc::now().year();
    let (proj, final_corpus) = projection_of(&goal, current_year);
    let cc = goal.currency_code.clone().unwrap_or_else(|| "INR".to_string());

    GoalResponse {
        id: goal.id.clone(),
        name: goal.name.clone(),
        target_amount: num(goal.target_amount),
        target_year: goal.target_year,
        currency_code: cc.clone(),
        currency_symbol: symbol_for(Some(&cc)),
        monthly_sip: num(goal.monthly_sip),
        top_up_amount: num(goal.top_up_amount),
        top_up_frequency: goal.top_up_frequency.as_ref().cloned().unwrap_or_else(|| "none".to_string()),
        allocation: goal.allocation.clone(),
        equity_growth: num(goal.equity_growth),
        debt_growth: num(goal.debt_growth),
        gold_growth: num(goal.gold_growth),
        years_remaining: (goal.target_year - current_year).max(1),
        projection: proj,
        final_corpus,
        risk_comparison: risk_comparison_of(&goal, current_year),
        created_at: goal.created_at.clone(),
        updated_at: goal.updated_at.clone(),
    }
}

#[derive(Serialize)]
pub struct ProjectionPoint {
    pub year: i32,
    pub projected_corpus: f64,
    pub goal_target: f64,
}

#[derive(Serialize)]
pub struct GoalResponse {
    pub id: String,
    pub name: String,
    pub target_amount: f64,
    pub target_year: i32,
    pub currency_code: String,
    pub currency_symbol: &'static str,
    pub monthly_sip: f64,
    pub top_up_amount: f64,
    pub top_up_frequency: String,
    pub allocation: String,
    pub equity_growth: f64,
    pub debt_growth: f64,
    pub gold_growth: f64,
    pub years_remaining: i32,
    pub projection: Vec<ProjectionPoint>,
    pub final_corpus: f64,
    pub risk_comparison: serde_json::Value,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Deserialize, Default)]
struct CreateGoalBody {
    name: Option<String>,
    target_amount: Option<serde_json::Value>,
    target_year: Option<serde_json::Value>,
    monthly_sip: Option<serde_json::Value>,
    allocation: Option<String>,
    top_up_frequency: Option<String>,
    currency_code: Option<String>,
    top_up_amount: Option<serde_json::Value>,
    equity_growth: Option<serde_json::Value>,
    debt_growth: Option<serde_json::Value>,
    gold_growth: Option<serde_json::Value>,
}

#[derive(Deserialize, Default)]
struct UpdateGoalBody {
    name: Option<serde_json::Value>,
    target_amount: Option<serde_json::Value>,
    target_year: Option<serde_json::Value>,
    monthly_sip: Option<serde_json::Value>,
    allocation: Option<serde_json::Value>,
    top_up_frequency: Option<serde_json::Value>,
    currency_code: Option<serde_json::Value>,
    top_up_amount: Option<serde_json::Value>,
    equity_growth: Option<serde_json::Value>,
    debt_growth: Option<serde_json::Value>,
    gold_growth: Option<serde_json::Value>,
}

#[derive(Deserialize, Default)]
struct MonteCarloQuery {
    runs: Option<String>,
}

#[derive(sqlx::FromRow)]
struct GoalRow {
    id: String,
    name: String,
    target_amount: Option<f64>,
    target_year: i32,
    currency_code: Option<String>,
    monthly_sip: Option<f64>,
    top_up_amount: Option<f64>,
    top_up_frequency: Option<String>,
    allocation: String,
    equity_growth: Option<f64>,
    debt_growth: Option<f64>,
    gold_growth: Option<f64>,
    created_at: String,
    updated_at: String,
    user_id: String,
}

fn validate_goal(
    name: Option<&str>,
    target_amount: Option<f64>,
    target_year: Option<i32>,
    monthly_sip: Option<f64>,
    allocation: Option<&str>,
    top_up_frequency: Option<&str>,
    currency_code: Option<&str>,
) -> Vec<String> {
    let mut errs = Vec::new();
    if name.map_or(true, |s| s.trim().is_empty()) {
        errs.push("Name can't be blank".into());
    }
    if target_amount.is_none() {
        errs.push("Target amount can't be blank".into());
    } else if target_amount.unwrap() <= 0.0 {
        errs.push("Target amount must be greater than 0".into());
    }
    if target_year.is_none() {
        errs.push("Target year can't be blank".into());
    } else {
        let ty = target_year.unwrap();
        if ty <= 2020 { errs.push("Target year must be greater than 2020".into()); }
        if ty >= 2080 { errs.push("Target year must be less than 2080".into()); }
    }
    if monthly_sip.is_none() {
        errs.push("Monthly sip is not a number".into());
    } else if monthly_sip.unwrap() < 0.0 {
        errs.push("Monthly sip must be greater than or equal to 0".into());
    }
    if allocation.map_or(true, |a| !ALLOCATIONS.contains(&a)) {
        errs.push("Allocation is not included in the list".into());
    }
    if top_up_frequency.map_or(true, |f| !TOP_UP_FREQUENCIES.contains(&f)) {
        errs.push("Top up frequency is not included in the list".into());
    }
    if let Some(cc) = currency_code {
        if !CURRENCY_CODES.contains(&cc) {
            errs.push("Currency code is not included in the list".into());
        }
    }
    errs
}

fn integer_of(v: Option<serde_json::Value>) -> Option<i32> {
    v.and_then(|v| v.as_i64()).map(|i| i as i32)
}

fn source_of(body: serde_json::Value) -> serde_json::Value {
    body.get("goal").cloned().unwrap_or(body)
}

pub async fn goals_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let rows: Vec<GoalRow> = query_as::<_, GoalRow>(
        "SELECT * FROM goals WHERE user_id = ? ORDER BY created_at DESC"
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let goals: Vec<GoalResponse> = rows.into_iter().map(goal_json).collect();
    Ok(Response::from_json(&goals)?)
}

pub async fn goals_show(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let row: Option<GoalRow> = query_as::<_, GoalRow>(
        "SELECT * FROM goals WHERE id = ? AND user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(row) = row else { return Err(AppError::NotFound("Record not found".into())); };
    Ok(Response::from_json(&goal_json(row))?)
}

pub async fn goals_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let source = source_of(body);

    let candidate = CreateGoalBody {
        name: source.get("name").and_then(|v| v.as_str()).map(|s| s.to_string()),
        target_amount: source.get("target_amount").cloned(),
        target_year: source.get("target_year").cloned(),
        monthly_sip: source.get("monthly_sip").cloned(),
        allocation: source.get("allocation").and_then(|v| v.as_str()).map(|s| s.to_string()),
        top_up_frequency: source.get("top_up_frequency").and_then(|v| v.as_str()).map(|s| s.to_string()),
        currency_code: source.get("currency_code").and_then(|v| v.as_str()).map(|s| s.to_string()),
        top_up_amount: source.get("top_up_amount").cloned(),
        equity_growth: source.get("equity_growth").cloned(),
        debt_growth: source.get("debt_growth").cloned(),
        gold_growth: source.get("gold_growth").cloned(),
    };

    let errs = validate_goal(
        candidate.name.as_deref(),
        candidate.target_amount.as_ref().and_then(|v| v.as_f64()),
        candidate.target_year.as_ref().and_then(|v| v.as_i64()).map(|v| v as i32),
        candidate.monthly_sip.as_ref().and_then(|v| v.as_f64()),
        candidate.allocation.as_deref(),
        candidate.top_up_frequency.as_deref(),
        candidate.currency_code.as_deref(),
    );
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let now = now_iso();
    let id = random_uuid();

    query(
        "INSERT INTO goals (id, user_id, name, target_amount, target_year, currency_code, monthly_sip,
         top_up_amount, top_up_frequency, allocation, equity_growth, debt_growth, gold_growth,
         created_at, updated_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
    )
    .bind(&id)
    .bind(user_id)
    .bind(candidate.name.unwrap())
    .bind(candidate.target_amount.as_ref().and_then(|v| v.as_f64()).unwrap())
    .bind(candidate.target_year.as_ref().and_then(|v| v.as_i64()).unwrap() as i32)
    .bind(candidate.currency_code.unwrap_or_else(|| "INR".to_string()))
    .bind(candidate.monthly_sip.as_ref().and_then(|v| v.as_f64()).unwrap_or(0.0))
    .bind(cast_decimal(candidate.top_up_amount.clone()).unwrap_or(0.0))
    .bind(candidate.top_up_frequency.unwrap_or_else(|| "none".to_string()))
    .bind(candidate.allocation.unwrap_or_else(|| "moderate".to_string()))
    .bind(cast_decimal(candidate.equity_growth.clone()).unwrap_or(12.0))
    .bind(cast_decimal(candidate.debt_growth.clone()).unwrap_or(7.0))
    .bind(cast_decimal(candidate.gold_growth.clone()).unwrap_or(8.0))
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    let row: Option<GoalRow> = query_as::<_, GoalRow>("SELECT * FROM goals WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&goal_json(row.unwrap()))?.with_status(201))
}

pub async fn goals_update(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let existing: Option<GoalRow> = query_as::<_, GoalRow>(
        "SELECT * FROM goals WHERE id = ? AND user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(existing) = existing else { return Err(AppError::NotFound("Record not found".into())); };

    let body: serde_json::Value = req.json().await?;
    let source = source_of(body);

    let candidate = UpdateGoalBody {
        name: source.get("name").cloned(),
        target_amount: source.get("target_amount").cloned(),
        target_year: source.get("target_year").cloned(),
        monthly_sip: source.get("monthly_sip").cloned(),
        allocation: source.get("allocation").cloned(),
        top_up_frequency: source.get("top_up_frequency").cloned(),
        currency_code: source.get("currency_code").cloned(),
        top_up_amount: source.get("top_up_amount").cloned(),
        equity_growth: source.get("equity_growth").cloned(),
        debt_growth: source.get("debt_growth").cloned(),
        gold_growth: source.get("gold_growth").cloned(),
    };

    let name = candidate.name.as_ref().and_then(|v| v.as_str()).map(|s| s.to_string()).or(Some(existing.name.clone()));
    let target_amount = candidate.target_amount.as_ref().and_then(|v| v.as_f64()).or(existing.target_amount);
    let target_year = candidate.target_year.as_ref().and_then(|v| v.as_i64()).map(|v| v as i32).or(Some(existing.target_year));
    let monthly_sip = candidate.monthly_sip.as_ref().and_then(|v| v.as_f64()).or(existing.monthly_sip);
    let allocation = candidate.allocation.as_ref().and_then(|v| v.as_str()).map(|s| s.to_string()).or(Some(existing.allocation.clone()));
    let top_up_frequency = candidate.top_up_frequency.as_ref().and_then(|v| v.as_str()).map(|s| s.to_string()).or(existing.top_up_frequency.clone());
    let currency_code = candidate.currency_code.as_ref().and_then(|v| v.as_str()).map(|s| s.to_string()).or(existing.currency_code.clone());

    let errs = validate_goal(
        name.as_deref(),
        target_amount,
        target_year,
        monthly_sip,
        allocation.as_deref(),
        top_up_frequency.as_deref(),
        currency_code.as_deref(),
    );
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let mut sets = Vec::new();
    let mut values: Vec<String> = Vec::new();

    macro_rules! put {
        ($key:expr, $value:expr) => {
            sets.push(format!("{} = ?", $key));
            values.push($value);
        };
    }

    if source.get("name").is_some() { put!("name", name.unwrap()); }
    if source.get("target_amount").is_some() { put!("target_amount", target_amount.unwrap().to_string()); }
    if source.get("target_year").is_some() { put!("target_year", target_year.unwrap().to_string()); }
    if source.get("monthly_sip").is_some() { put!("monthly_sip", monthly_sip.unwrap().to_string()); }
    if source.get("allocation").is_some() { put!("allocation", allocation.unwrap()); }
    if source.get("top_up_frequency").is_some() { put!("top_up_frequency", top_up_frequency.unwrap()); }
    if source.get("currency_code").is_some() { put!("currency_code", currency_code.unwrap_or_else(|| "INR".to_string())); }
    if source.get("top_up_amount").is_some() { 
        let v = source.get("top_up_amount").unwrap();
        put!("top_up_amount", v.as_f64().unwrap_or(0.0).to_string()); 
    }
    if source.get("equity_growth").is_some() { 
        let v = source.get("equity_growth").unwrap();
        put!("equity_growth", v.as_f64().unwrap_or(0.0).to_string()); 
    }
    if source.get("debt_growth").is_some() { 
        let v = source.get("debt_growth").unwrap();
        put!("debt_growth", v.as_f64().unwrap_or(0.0).to_string()); 
    }
    if source.get("gold_growth").is_some() { 
        let v = source.get("gold_growth").unwrap();
        put!("gold_growth", v.as_f64().unwrap_or(0.0).to_string()); 
    }

    if !sets.is_empty() {
        sets.push("updated_at = ?".to_string());
        values.push(now_iso());

        let sql = format!("UPDATE goals SET {} WHERE id = ?", sets.join(", "));
        let mut q = query(&sql);
        for v in &values {
            q = q.bind(v);
        }
        q = q.bind(&id);
        q.execute(db).await.map_err(AppError::Database)?;
    }

    let row: Option<GoalRow> = query_as::<_, GoalRow>("SELECT * FROM goals WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&goal_json(row.unwrap()))?)
}

pub async fn goals_delete(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let result = query("DELETE FROM goals WHERE id = ? AND user_id = ?")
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

pub async fn goals_monte_carlo(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let goal: Option<GoalRow> = query_as::<_, GoalRow>(
        "SELECT * FROM goals WHERE id = ? AND user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(goal) = goal else { return Err(AppError::NotFound("Goal not found".into())); };

    let query_params: MonteCarloQuery = req.query().unwrap_or_default();
    let runs = query_params.runs.as_deref()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(500)
        .clamp(100, 1000);

    let current_year = Utc::now().year();
    let months = (goal.target_year - current_year) * 12;
    let target = num(goal.target_amount);
    let preset = preset_of(&goal.allocation);
    let mean = blended_cagr(preset, num(goal.equity_growth), num(goal.debt_growth), num(goal.gold_growth));
    let sigma = (preset.0 as f64 * 0.18).max(2.0);
    let monthly = num(goal.monthly_sip) + top_up_monthly(goal.top_up_amount, goal.top_up_frequency.as_deref());

    let mut years = Vec::new();
    let mut samples: Vec<Vec<f64>> = Vec::new();
    let mut hits = 0;

    if months > 0 {
        for y in 1..=((months as f64 / 12.0).ceil() as i32) {
            years.push(current_year + y);
            samples.push(Vec::new());
        }

        for _ in 0..runs {
            let annual = mean + sigma * rand_normal();
            let rate = (1.0 + annual / 100.0).powf(1.0 / 12.0) - 1.0;
            let mut corpus = 0.0;
            for m in 1..=months {
                corpus += monthly;
                corpus *= 1.0 + rate;
                if m % 12 == 0 {
                    samples[((m / 12) - 1) as usize].push(corpus);
                }
            }
            if corpus >= target {
                hits += 1;
            }
        }
    }

    fn percentile(xs: &[f64], p: f64) -> f64 {
        if xs.is_empty() { return 0.0; }
        let mut sorted = xs.to_vec();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let idx = ((sorted.len() - 1) as f64 * p).floor() as usize;
        round2(sorted[idx.min(sorted.len() - 1)])
    }

    let yearly = years.into_iter().enumerate().map(|(i, year)| serde_json::json!({
        "year": year,
        "p10": percentile(&samples[i], 0.1),
        "p50": percentile(&samples[i], 0.5),
        "p90": percentile(&samples[i], 0.9),
        "target": round2(target),
    })).collect::<Vec<_>>();

    Ok(Response::from_json(&serde_json::json!({
        "runs": runs,
        "years": yearly,
        "probability": if months > 0 { ((hits as f64 / runs as f64) * 100.0).round() as i32 } else { 0 },
    }))?)
}

pub async fn goals_risk_comparison(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let goal: Option<GoalRow> = query_as::<_, GoalRow>(
        "SELECT * FROM goals WHERE id = ? AND user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(goal) = goal else { return Err(AppError::NotFound("Goal not found".into())); };

    Ok(Response::from_json(&risk_comparison_of(&goal, Utc::now().year()))?)
}

fn rand_normal() -> f64 {
    use rand::Rng;
    let mut rng = rand::rng();
    let u1: f64 = rng.random();
    let u2: f64 = rng.random();
    (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
}