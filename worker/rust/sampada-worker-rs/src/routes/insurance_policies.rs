//! InsurancePolicies routes — index, show, create, update, destroy.
//! Ported from worker/src/api/insurance_policies.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::random_uuid;
use crate::util::{now_iso, today_iso};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};

const POLICY_TYPES: &[&str] = &["health", "term_life", "vehicle", "other"];
const PREMIUM_FREQUENCIES: &[&str] = &["monthly", "quarterly", "yearly"];

#[derive(Serialize)]
pub struct PolicyResponse {
    pub id: String,
    pub policy_type: Option<String>,
    pub provider_name: Option<String>,
    pub premium_amount: Option<f64>,
    pub premium_frequency: Option<String>,
    pub coverage_amount: Option<f64>,
    pub renewal_date: Option<String>,
    pub notes: Option<String>,
    pub created_at: String,
}

#[derive(Deserialize, Default)]
struct CreatePolicyBody {
    policy_type: Option<String>,
    provider_name: Option<String>,
    premium_amount: Option<serde_json::Value>,
    premium_frequency: Option<String>,
    coverage_amount: Option<serde_json::Value>,
    renewal_date: Option<String>,
    notes: Option<String>,
}

#[derive(Deserialize, Default)]
struct UpdatePolicyBody {
    policy_type: Option<serde_json::Value>,
    provider_name: Option<serde_json::Value>,
    premium_amount: Option<serde_json::Value>,
    premium_frequency: Option<serde_json::Value>,
    coverage_amount: Option<serde_json::Value>,
    renewal_date: Option<serde_json::Value>,
    notes: Option<serde_json::Value>,
}

#[derive(sqlx::FromRow)]
struct PolicyRow {
    id: String,
    policy_type: Option<String>,
    provider_name: Option<String>,
    premium_amount: Option<f64>,
    premium_frequency: Option<String>,
    coverage_amount: Option<f64>,
    renewal_date: Option<String>,
    notes: Option<String>,
    created_at: String,
    updated_at: String,
    user_id: String,
}

fn policy_json(p: PolicyRow) -> PolicyResponse {
    PolicyResponse {
        id: p.id,
        policy_type: p.policy_type,
        provider_name: p.provider_name,
        premium_amount: p.premium_amount,
        premium_frequency: p.premium_frequency,
        coverage_amount: p.coverage_amount,
        renewal_date: p.renewal_date,
        notes: p.notes,
        created_at: p.created_at,
    }
}

fn validate_policy(
    policy_type: Option<&str>,
    provider_name: Option<&str>,
    premium_amount: Option<f64>,
    premium_frequency: Option<&str>,
    coverage_amount: Option<f64>,
) -> Vec<String> {
    let mut errs = Vec::new();
    if policy_type.map_or(true, |pt| !POLICY_TYPES.contains(&pt)) {
        errs.push("Policy type is not included in the list".into());
    }
    if provider_name.map_or(true, |s| s.trim().is_empty()) {
        errs.push("Provider name can't be blank".into());
    }
    if let Some(p) = premium_amount {
        if p < 0.0 { errs.push("Premium amount must be greater than or equal to 0".into()); }
    }
    if premium_frequency.map_or(true, |pf| !PREMIUM_FREQUENCIES.contains(&pf)) {
        errs.push("Premium frequency is not included in the list".into());
    }
    if let Some(c) = coverage_amount {
        if c <= 0.0 { errs.push("Coverage amount must be greater than 0".into()); }
    }
    errs
}

pub async fn insurance_policies_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let today = today_iso();
    let rows: Vec<PolicyRow> = query_as::<_, PolicyRow>(
        "SELECT * FROM insurance_policies WHERE user_id = ? AND (renewal_date IS NULL OR renewal_date >= ?) ORDER BY created_at DESC"
    )
    .bind(user_id)
    .bind(&today)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let policies: Vec<PolicyResponse> = rows.into_iter().map(policy_json).collect();
    Ok(Response::from_json(&policies)?)
}

pub async fn insurance_policies_show(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let row: Option<PolicyRow> = query_as::<_, PolicyRow>(
        "SELECT * FROM insurance_policies WHERE id = ? AND user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(row) = row else { return Err(AppError::NotFound("Record not found".into())); };
    Ok(Response::from_json(&policy_json(row))?)
}

pub async fn insurance_policies_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let source = body.get("insurance_policy").cloned().unwrap_or(body);

    let policy_type = source.get("policy_type").and_then(|v| v.as_str());
    let provider_name = source.get("provider_name").and_then(|v| v.as_str()).map(|s| s.trim()).filter(|s| !s.is_empty());
    let premium_amount = source.get("premium_amount").and_then(|v| v.as_f64());
    let premium_frequency = source.get("premium_frequency").and_then(|v| v.as_str());
    let coverage_amount = source.get("coverage_amount").and_then(|v| v.as_f64());

    let errs = validate_policy(policy_type, provider_name, premium_amount, premium_frequency, coverage_amount);
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let now = now_iso();
    let id = random_uuid();

    query(
        "INSERT INTO insurance_policies (id, user_id, policy_type, provider_name, premium_amount, premium_frequency, coverage_amount, renewal_date, notes, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
    )
    .bind(&id)
    .bind(user_id)
    .bind(policy_type.unwrap())
    .bind(provider_name.unwrap())
    .bind(premium_amount)
    .bind(premium_frequency.unwrap())
    .bind(coverage_amount.unwrap())
    .bind(source.get("renewal_date").and_then(|v| v.as_str()).filter(|s| !s.is_empty()))
    .bind(source.get("notes").and_then(|v| v.as_str()).filter(|s| !s.is_empty()))
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    let row: Option<PolicyRow> = query_as::<_, PolicyRow>("SELECT * FROM insurance_policies WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&policy_json(row.unwrap()))?.with_status(201))
}

pub async fn insurance_policies_update(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let existing: Option<PolicyRow> = query_as::<_, PolicyRow>(
        "SELECT * FROM insurance_policies WHERE id = ? AND user_id = ?"
    )
    .bind(&id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    let Some(existing) = existing else { return Err(AppError::NotFound("Record not found".into())); };

    let body: serde_json::Value = req.json().await?;
    let source = body.get("insurance_policy").cloned().unwrap_or(body);

    let has = |k: &str| source.get(k).is_some();

    let policy_type = if has("policy_type") {
        source.get("policy_type").and_then(|v| v.as_str())
    } else { existing.policy_type.as_deref() };
    let provider_name = if has("provider_name") {
        source.get("provider_name").and_then(|v| v.as_str()).map(|s| s.trim()).filter(|s| !s.is_empty())
    } else { existing.provider_name.as_deref() };
    let premium_amount = if has("premium_amount") {
        source.get("premium_amount").and_then(|v| v.as_f64())
    } else { existing.premium_amount };
    let premium_frequency = if has("premium_frequency") {
        source.get("premium_frequency").and_then(|v| v.as_str())
    } else { existing.premium_frequency.as_deref() };
    let coverage_amount = if has("coverage_amount") {
        source.get("coverage_amount").and_then(|v| v.as_f64())
    } else { existing.coverage_amount };
    let renewal_date = if has("renewal_date") {
        source.get("renewal_date").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
    } else { existing.renewal_date.as_deref() };
    let notes = if has("notes") {
        source.get("notes").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
    } else { existing.notes.as_deref() };

    let errs = validate_policy(policy_type, provider_name, premium_amount, premium_frequency, coverage_amount);
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let mut sets = Vec::new();
    let mut values: Vec<String> = Vec::new();

    if has("policy_type") { sets.push("policy_type = ?"); values.push(policy_type.unwrap().to_string()); }
    if has("provider_name") { sets.push("provider_name = ?"); values.push(provider_name.unwrap().to_string()); }
    if has("premium_amount") { sets.push("premium_amount = ?"); values.push(premium_amount.unwrap().to_string()); }
    if has("premium_frequency") { sets.push("premium_frequency = ?"); values.push(premium_frequency.unwrap().to_string()); }
    if has("coverage_amount") { sets.push("coverage_amount = ?"); values.push(coverage_amount.unwrap().to_string()); }
    if has("renewal_date") { sets.push("renewal_date = ?"); values.push(renewal_date.unwrap().to_string()); }
    if has("notes") { sets.push("notes = ?"); values.push(notes.unwrap().to_string()); }

    if !sets.is_empty() {
        sets.push("updated_at = ?");
        values.push(now_iso());

        let sql = format!("UPDATE insurance_policies SET {} WHERE id = ?", sets.join(", "));
        let mut q = query(&sql);
        for v in &values {
            q = q.bind(v);
        }
        q = q.bind(&id);
        q.execute(db).await.map_err(AppError::Database)?;
    }

    let row: Option<PolicyRow> = query_as::<_, PolicyRow>("SELECT * FROM insurance_policies WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&policy_json(row.unwrap()))?)
}

pub async fn insurance_policies_delete(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let result = query("DELETE FROM insurance_policies WHERE id = ? AND user_id = ?")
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