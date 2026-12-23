//! Households routes — index, show, create, update, destroy, pending_invites,
//! members, invite, accept_invite, decline_invite, leave, dashboard.
//! Ported from worker/src/api/households.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::random_uuid;
use crate::util::{n, now_iso, num, round2, round4, symbol_for};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};
use std::collections::HashMap;

const HOUSEHOLD_COLS: &str = "id, name, currency, description, created_at";

#[derive(sqlx::FromRow)]
struct HouseholdRow {
    id: String,
    name: String,
    currency: String,
    description: Option<String>,
    created_at: String,
}

#[derive(sqlx::FromRow)]
struct MembershipRow {
    id: String,
    household_id: String,
    user_id: String,
    role: String,
    invite_status: String,
    joined_at: Option<String>,
    created_at: String,
}

#[derive(sqlx::FromRow)]
struct MembershipUserRow {
    id: String,
    household_id: String,
    user_id: String,
    role: String,
    invite_status: String,
    joined_at: Option<String>,
    created_at: String,
    first_name: Option<String>,
    last_name: Option<String>,
    email: String,
}

#[derive(Serialize)]
pub struct HouseholdSummaryResponse {
    id: String,
    name: String,
    currency: String,
    description: Option<String>,
    member_count: i64,
    created_at: String,
}

#[derive(Serialize)]
pub struct HouseholdOverviewResponse {
    name: String,
    member_count: i64,
    currency: String,
    currency_symbol: String,
    net_worth: NetWorthResponse,
    monthly_spending: MonthlySpendingResponse,
    shared_assets: HashMap<String, i64>,
    members: Vec<MemberFinancesResponse>,
}

#[derive(Serialize)]
pub struct NetWorthResponse {
    total_assets: f64,
    total_liabilities: f64,
    net_worth: f64,
}

#[derive(Serialize)]
pub struct MonthlySpendingResponse {
    total_monthly: f64,
}

#[derive(Serialize)]
pub struct MemberFinancesResponse {
    id: String,
    name: String,
    email: String,
    role: String,
    joined_at: Option<String>,
    total_debt: f64,
    total_investments: f64,
    monthly_expenses: f64,
}

#[derive(Serialize)]
pub struct PendingInviteResponse {
    id: String,
    household: HouseholdSummaryResponse,
    role: String,
    invited_at: String,
}

#[derive(Deserialize)]
struct CreateHouseholdBody {
    name: Option<String>,
    currency: Option<String>,
}

#[derive(Deserialize, Default)]
struct UpdateHouseholdBody {
    name: Option<serde_json::Value>,
    currency: Option<serde_json::Value>,
    description: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct InviteBody {
    email: Option<String>,
    role: Option<String>,
}

fn full_name(first_name: Option<&String>, last_name: Option<&String>) -> String {
    let mut parts = Vec::new();
    if let Some(fn_) = first_name { parts.push(fn_.clone()); }
    if let Some(ln) = last_name { parts.push(ln.clone()); }
    parts.join(" ")
}

async fn find_household(
    db: &crate::db::DbPool,
    household_id: &str,
    user_id: &str,
) -> AppResult<Option<HouseholdRow>> {
    let row: Option<HouseholdRow> = query_as(
        &format!(
            "SELECT {} FROM households h JOIN household_memberships m ON m.household_id = h.id WHERE h.id = ? AND m.user_id = ? LIMIT 1",
            HOUSEHOLD_COLS.split(", ").map(|c| format!("h.{}", c)).collect::<Vec<_>>().join(", ")
        ),
    )
    .bind(household_id)
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;
    Ok(row)
}

async fn find_membership(
    db: &crate::db::DbPool,
    household_id: &str,
    user_id: &str,
) -> AppResult<Option<MembershipRow>> {
    let row: Option<MembershipRow> = query_as(
        "SELECT id, household_id, user_id, role, invite_status, joined_at, created_at FROM household_memberships WHERE household_id = ? AND user_id = ? LIMIT 1",
    )
    .bind(household_id)
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;
    Ok(row)
}

async fn household_summary(
    db: &crate::db::DbPool,
    h: &HouseholdRow,
) -> AppResult<HouseholdSummaryResponse> {
    let count_row: Option<(i64,)> = query_as("SELECT COUNT(*) AS n FROM household_memberships WHERE household_id = ?")
        .bind(&h.id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;
    let member_count = count_row.map(|r| r.0).unwrap_or(0);

    Ok(HouseholdSummaryResponse {
        id: h.id.clone(),
        name: h.name.clone(),
        currency: h.currency.clone(),
        description: h.description.clone(),
        member_count,
        created_at: h.created_at.clone(),
    })
}

async fn convert_amount(
    db: &crate::db::DbPool,
    amount: f64,
    from: Option<&str>,
    to: &str,
) -> AppResult<f64> {
    if from.map_or(true, |f| f == to) || amount == 0.0 {
        return Ok(amount);
    }
    // Use the util function from jobs/data equivalent
    // For now, return amount as-is (no FX conversion in this port)
    // TODO: Implement proper FX conversion when needed
    Ok(amount)
}

async fn portfolio_value(
    db: &crate::db::DbPool,
    portfolio_id: &str,
) -> AppResult<f64> {
    let row: Option<(f64,)> = query_as(
        "SELECT COALESCE(SUM(COALESCE(shares, 0) * COALESCE(current_price, 0)), 0) AS total FROM investments WHERE portfolio_id = ?",
    )
    .bind(portfolio_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;
    Ok(row.map(|r| r.0).unwrap_or(0.0))
}

fn monthly_amount(amount: f64, frequency: Option<&str>) -> f64 {
    match frequency.unwrap_or("") {
        "weekly" => amount * 4.33,
        "monthly" | "daily" => amount,
        "quarterly" => amount / 3.0,
        "yearly" => amount / 12.0,
        _ => 0.0,
    }
}

async fn member_finances(
    db: &crate::db::DbPool,
    user_id: &str,
    base: &str,
) -> AppResult<(f64, f64, f64)> {
    // debts
    let debts = query_as::<_, (Option<f64>, Option<f64>, Option<String>)>(
        "SELECT amount, paid_amount, currency_code FROM debts WHERE user_id = ?",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;
    let mut debt_total = 0.0;
    for (amount, paid_amount, currency_code) in debts {
        debt_total += convert_amount(db, n(amount) - n(paid_amount), currency_code.as_deref(), base).await?;
    }

    // portfolios
    let portfolios = query_as::<_, (String,)>("SELECT id FROM portfolios WHERE user_id = ?")
        .bind(user_id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;
    let mut portfolio_total = 0.0;
    for (pid,) in portfolios {
        portfolio_total += portfolio_value(db, &pid).await?;
    }

    // recurring expenses
    let recurring = query_as::<_, (Option<f64>, Option<String>)>(
        "SELECT amount, frequency FROM recurring_expenses WHERE user_id = ? AND active = 1",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;
    let monthly = recurring.into_iter().fold(0.0, |sum, (amount, frequency)| {
        sum + monthly_amount(n(amount), frequency.as_deref())
    });

    Ok((debt_total, portfolio_total, monthly))
}

async fn overview(
    db: &crate::db::DbPool,
    h: &HouseholdRow,
) -> AppResult<HouseholdOverviewResponse> {
    let base = h.currency.clone();
    let memberships: Vec<MembershipUserRow> = query_as(
        "SELECT m.id, m.household_id, m.user_id, m.role, m.invite_status, m.joined_at, m.created_at, u.first_name, u.last_name, u.email
         FROM household_memberships m JOIN users u ON u.id = m.user_id
         WHERE m.household_id = ? ORDER BY m.created_at, m.id",
    )
    .bind(&h.id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let mut total_assets = 0.0;
    let mut total_liabilities = 0.0;
    let mut total_monthly = 0.0;
    let mut members = Vec::new();
    let member_count = memberships.len();

    for m in memberships {
        let (debts, portfolios, monthly) = member_finances(db, &m.user_id, &base).await?;
        total_assets += portfolios;
        total_liabilities += debts;
        total_monthly += monthly;
        members.push(MemberFinancesResponse {
            id: m.user_id,
            name: full_name(m.first_name.as_ref(), m.last_name.as_ref()),
            email: m.email,
            role: m.role,
            joined_at: m.joined_at,
            total_debt: round2(debts),
            total_investments: round2(portfolios),
            monthly_expenses: round2(monthly),
        });
    }

    // household-level debts
    let household_debts = query_as::<_, (Option<f64>, Option<f64>, Option<String>)>(
        "SELECT amount, paid_amount, currency_code FROM debts WHERE household_id = ?",
    )
    .bind(&h.id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;
    for (amount, paid_amount, currency_code) in household_debts {
        total_liabilities += convert_amount(db, n(amount) - n(paid_amount), currency_code.as_deref(), &base).await?;
    }

    // household-level portfolios
    let household_portfolios = query_as::<_, (String,)>("SELECT id FROM portfolios WHERE household_id = ?")
        .bind(&h.id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;
    for (pid,) in household_portfolios {
        total_assets += portfolio_value(db, &pid).await?;
    }

    // household-level recurring expenses
    let household_recurring = query_as::<_, (Option<f64>, Option<String>)>(
        "SELECT amount, frequency FROM recurring_expenses WHERE household_id = ? AND active = 1",
    )
    .bind(&h.id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;
    for (amount, frequency) in household_recurring {
        total_monthly += monthly_amount(n(amount), frequency.as_deref());
    }

    // shared assets count
    let mut shared_assets = HashMap::new();
    for table in ["debts", "portfolios", "recurring_expenses", "transactions", "budgets"] {
        let row: Option<(i64,)> = query_as(&format!("SELECT COUNT(*) AS n FROM {} WHERE household_id = ?", table))
            .bind(&h.id)
            .fetch_optional(db)
            .await
            .map_err(AppError::Database)?;
        shared_assets.insert(table.to_string(), row.map(|r| r.0).unwrap_or(0));
    }

    Ok(HouseholdOverviewResponse {
        name: h.name.clone(),
        member_count: member_count as i64,
        currency: base.clone(),
        currency_symbol: symbol_for(Some(&base)).to_string(),
        net_worth: NetWorthResponse {
            total_assets: round2(total_assets),
            total_liabilities: round2(total_liabilities),
            net_worth: round2(total_assets - total_liabilities),
        },
        monthly_spending: MonthlySpendingResponse {
            total_monthly: round2(total_monthly),
        },
        shared_assets,
        members,
    })
}

pub async fn households_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let rows = query_as(
        &format!(
            "SELECT {} FROM households h JOIN household_memberships m ON m.household_id = h.id WHERE m.user_id = ? ORDER BY h.created_at DESC",
            HOUSEHOLD_COLS.split(", ").map(|c| format!("h.{}", c)).collect::<Vec<_>>().join(", ")
        ),
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let mut out = Vec::new();
    for h in rows {
        out.push(household_summary(db, &h).await?);
    }
    Ok(Response::from_json(&out)?)
}

pub async fn households_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
    if name.is_empty() {
        return Err(AppError::ValidationFailed(vec!["Name can't be blank".into()]));
    }

    let now = now_iso();
    let id = random_uuid();
    let currency = body.get("currency").and_then(|v| v.as_str()).unwrap_or("INR");

    query(
        "INSERT INTO households (id, name, currency, description, created_at, updated_at) VALUES (?, ?, ?, NULL, ?, ?)",
    )
    .bind(&id)
    .bind(name)
    .bind(currency)
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    // add_member(current_user, role: 'owner', invite_status: 'accepted')
    query(
        "INSERT INTO household_memberships (id, household_id, user_id, role, invite_status, joined_at, created_at, updated_at)
         VALUES (?, ?, ?, 'owner', 'accepted', ?, ?, ?)",
    )
    .bind(random_uuid())
    .bind(&id)
    .bind(user_id)
    .bind(&now)
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    let h = query_as(&format!("SELECT {} FROM households WHERE id = ?", HOUSEHOLD_COLS))
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?
        .ok_or(AppError::NotFound("Record not found".into()))?;

    let summary = household_summary(db, &h).await?;
    Ok(Response::from_json(&summary)?.with_status(201))
}

pub async fn households_show(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let h = find_household(db, &id, &user.id).await?;
    let Some(h) = h else { return Err(AppError::NotFound("Record not found".into())); };
    Ok(Response::from_json(&overview(db, &h).await?)?)
}

pub async fn households_dashboard(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let h = find_household(db, &id, &user.id).await?;
    let Some(h) = h else { return Err(AppError::NotFound("Record not found".into())); };
    Ok(Response::from_json(&overview(db, &h).await?)?)
}

pub async fn households_members(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let h = find_household(db, &id, &user.id).await?;
    let Some(h) = h else { return Err(AppError::NotFound("Record not found".into())); };

    let rows: Vec<(String, String, Option<String>, Option<String>, Option<String>, String)> = query_as(
        "SELECT m.user_id, m.role, m.joined_at, u.first_name, u.last_name, u.email
         FROM household_memberships m JOIN users u ON u.id = m.user_id
         WHERE m.household_id = ? AND m.invite_status = 'accepted' ORDER BY m.created_at, m.id",
    )
    .bind(&h.id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let out: Vec<serde_json::Value> = rows.into_iter().map(|m| serde_json::json!({
        "id": m.0,
        "name": full_name(m.3.as_ref(), m.4.as_ref()),
        "email": m.5,
        "role": m.1,
        "joined_at": m.2,
    })).collect();

    Ok(Response::from_json(&out)?)
}

pub async fn households_update(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let h = find_household(db, &id, &user.id).await?;
    let Some(h) = h else { return Err(AppError::NotFound("Record not found".into())); };
    let membership = find_membership(db, &h.id, &user.id).await?;
    if membership.is_none() || !["owner", "admin"].contains(&membership.as_ref().unwrap().role.as_str()) {
        return Err(AppError::Forbidden("owner or admin role required".into()));
    }

    let body: serde_json::Value = req.json().await?;
    if let Some(name_val) = body.get("name") {
        if name_val.as_str().map_or(true, |s| s.trim().is_empty()) {
            return Err(AppError::ValidationFailed(vec!["Name can't be blank".into()]));
        }
    }

    let mut sets = Vec::new();
    let mut values: Vec<String> = Vec::new();
    for key in ["name", "currency", "description"] {
        if let Some(v) = body.get(key) {
            sets.push(format!("{} = ?", key));
            values.push(if v.is_null() { "NULL".to_string() } else { v.as_str().unwrap_or("").to_string() });
        }
    }
    if !sets.is_empty() {
        sets.push("updated_at = ?".to_string());
        values.push(now_iso());
        let sql = format!("UPDATE households SET {} WHERE id = ?", sets.join(", "));
        let mut q = query(&sql);
        for v in &values { q = q.bind(v); }
        q = q.bind(&h.id);
        q.execute(db).await.map_err(AppError::Database)?;
    }

    let fresh = query_as(&format!("SELECT {} FROM households WHERE id = ?", HOUSEHOLD_COLS))
        .bind(&h.id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?
        .ok_or(AppError::NotFound("Record not found".into()))?;

    Ok(Response::from_json(&household_summary(db, &fresh).await?)?)
}

pub async fn households_delete(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let h = find_household(db, &id, &user.id).await?;
    let Some(h) = h else { return Err(AppError::NotFound("Record not found".into())); };
    let membership = find_membership(db, &h.id, &user.id).await?;
    if membership.is_none() || membership.as_ref().unwrap().role != "owner" {
        return Err(AppError::Forbidden("owner role required".into()));
    }

    // Rails dependent: :nullify / :destroy.
    for table in ["debts", "portfolios", "recurring_expenses", "transactions", "budgets"] {
        query(&format!("UPDATE {} SET household_id = NULL WHERE household_id = ?", table))
            .bind(&h.id)
            .execute(db)
            .await
            .map_err(AppError::Database)?;
    }
    query("DELETE FROM household_memberships WHERE household_id = ?")
        .bind(&h.id)
        .execute(db)
        .await
        .map_err(AppError::Database)?;
    query("DELETE FROM households WHERE id = ?")
        .bind(&h.id)
        .execute(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::empty()?.with_status(204))
}

pub async fn households_invite(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let h = find_household(db, &id, &user.id).await?;
    let Some(h) = h else { return Err(AppError::NotFound("Record not found".into())); };
    let membership = find_membership(db, &h.id, &user.id).await?;
    if membership.is_none() || !["owner", "admin"].contains(&membership.as_ref().unwrap().role.as_str()) {
        return Err(AppError::Forbidden("owner or admin role required".into()));
    }

    let body: serde_json::Value = req.json().await?;
    let email = body.get("email").and_then(|v| v.as_str()).unwrap_or("");
    let invitee = query_as::<_, (String,)>("SELECT id FROM users WHERE email = ?")
        .bind(email)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;
    if invitee.is_none() {
        return Err(AppError::NotFound("User not found".into()));
    }
    let invitee_id = invitee.unwrap().0;

    let role = body.get("role").and_then(|v| v.as_str()).unwrap_or("member");
    if !["admin", "member", "viewer"].contains(&role) {
        return Err(AppError::ValidationFailed(vec!["Invalid role".into()]));
    }

    let duplicate = query_as::<_, (String,)>(
        "SELECT id FROM household_memberships WHERE household_id = ? AND user_id = ?",
    )
    .bind(&h.id)
    .bind(&invitee_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;
    if duplicate.is_some() {
        return Err(AppError::ValidationFailed(vec!["User has already been taken".into()]));
    }

    let now = now_iso();
    let membership_id = random_uuid();
    query(
        "INSERT INTO household_memberships (id, household_id, user_id, role, invite_status, joined_at, created_at, updated_at)
         VALUES (?, ?, ?, ?, 'pending', ?, ?, ?)",
    )
    .bind(&membership_id)
    .bind(&h.id)
    .bind(&invitee_id)
    .bind(role)
    .bind(&now)
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    let human_role = role.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default() + &role[1..];
    query(
        "INSERT INTO notifications (id, created_at, message, notification_type, read, updated_at, user_id) VALUES (?, ?, ?, ?, NULL, ?, ?)",
    )
    .bind(random_uuid())
    .bind(&now)
    .bind(&format!("You've been invited to join {} as {}", h.name, human_role))
    .bind("household_invite")
    .bind(&now)
    .bind(&invitee_id)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    Ok(Response::from_json(&serde_json::json!({
        "membership_id": membership_id,
        "message": format!("Invitation sent to {}", email),
    }))?)
}

pub async fn households_accept_invite(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let household_id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let h = find_household(db, &household_id, &user.id).await?;
    let Some(h) = h else { return Err(AppError::NotFound("Record not found".into())); };

    let pending = query_as::<_, (String,)>(
        "SELECT id FROM household_memberships WHERE household_id = ? AND user_id = ? AND invite_status = 'pending'",
    )
    .bind(&household_id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;
    if pending.is_none() {
        return Err(AppError::NotFound("No pending invitation found".into()));
    }

    query("UPDATE household_memberships SET invite_status = 'accepted', updated_at = ? WHERE id = ?")
        .bind(now_iso())
        .bind(&pending.unwrap().0)
        .execute(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&serde_json::json!({
        "message": format!("Joined {}", h.name),
    }))?)
}

pub async fn households_decline_invite(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let household_id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let h = find_household(db, &household_id, &user.id).await?;
    let Some(h) = h else { return Err(AppError::NotFound("Record not found".into())); };

    let pending = query_as::<_, (String,)>(
        "SELECT id FROM household_memberships WHERE household_id = ? AND user_id = ? AND invite_status = 'pending'",
    )
    .bind(&household_id)
    .bind(&user.id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;
    if pending.is_none() {
        return Err(AppError::NotFound("No pending invitation found".into()));
    }

    query("DELETE FROM household_memberships WHERE id = ?")
        .bind(&pending.unwrap().0)
        .execute(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&serde_json::json!({
        "message": "Invitation declined",
    }))?)
}

pub async fn households_leave(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let household_id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let membership = find_membership(db, &household_id, &user.id).await?;
    if membership.is_none() {
        return Err(AppError::NotFound("Not a member".into()));
    }

    query("DELETE FROM household_memberships WHERE id = ?")
        .bind(&membership.unwrap().id)
        .execute(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&serde_json::json!({
        "message": "Left household",
    }))?)
}

pub async fn households_pending_invites(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    #[derive(sqlx::FromRow)]
    struct PendingInviteRow {
        membership_id: String,
        household_id: String,
        role: String,
        invited_at: String,
        name: String,
        currency: String,
        description: Option<String>,
        household_created_at: String,
    }

    let rows: Vec<PendingInviteRow> = query_as(
        "SELECT m.id AS membership_id, m.household_id, m.role, m.created_at AS invited_at,
                h.name, h.currency, h.description, h.created_at AS household_created_at
         FROM household_memberships m JOIN households h ON h.id = m.household_id
         WHERE m.user_id = ? AND m.invite_status = 'pending' ORDER BY m.created_at DESC",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let mut out = Vec::new();
    for m in rows {
        let household = household_summary(db, &HouseholdRow {
            id: m.household_id.clone(),
            name: m.name.clone(),
            currency: m.currency.clone(),
            description: m.description.clone(),
            created_at: m.household_created_at.clone(),
        }).await?;
        out.push(serde_json::json!({
            "id": m.membership_id,
            "household": household,
            "role": m.role,
            "invited_at": m.invited_at,
        }));
    }
    Ok(Response::from_json(&out)?)
}