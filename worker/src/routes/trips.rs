//! Trips routes — index, show, create, update, destroy, and nested
//! trip_members, trip_expenses, trip_settlements, trip_categories.
//! Ported from worker/src/api/trips.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::random_uuid;
use crate::util::{n, now_iso, num, round2};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};
use std::collections::HashMap;
use futures::try_join;

const TRIP_KEYS: &[&str] = &["name", "destination", "start_date", "end_date", "currency", "group_type", "status", "total_budget", "notes"];

const DEFAULT_CATEGORIES: &[(&str, &str)] = &[
    ("Travel", "#3B82F6"),
    ("Commute", "#8B5CF6"),
    ("Food", "#F59E0B"),
    ("Stays", "#10B981"),
    ("Activities", "#EC4899"),
    ("Misc", "#6B7280"),
];

#[derive(sqlx::FromRow)]
struct TripRow {
    id: String,
    user_id: String,
    name: String,
    destination: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
    currency: Option<String>,
    group_type: Option<String>,
    status: Option<String>,
    total_budget: Option<f64>,
    notes: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(sqlx::FromRow)]
struct MemberRow {
    id: String,
    trip_id: String,
    name: String,
    email: Option<String>,
    role: Option<String>,
    added_at: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(sqlx::FromRow)]
struct CategoryRow {
    id: String,
    trip_id: String,
    name: Option<String>,
    color: Option<String>,
    budget: Option<f64>,
    created_at: String,
    updated_at: String,
}

#[derive(sqlx::FromRow)]
struct ExpenseRow {
    id: String,
    trip_id: String,
    trip_member_id: String,
    trip_category_id: Option<String>,
    amount: Option<f64>,
    description: Option<String>,
    expense_date: Option<String>,
    split_type: Option<String>,
    split_details: Option<String>,
}

#[derive(sqlx::FromRow)]
struct SettlementRow {
    id: String,
    trip_id: String,
    from_trip_member_id: String,
    to_trip_member_id: String,
    amount: Option<f64>,
    settled_at: Option<String>,
    notes: Option<String>,
    created_at: String,
}

#[derive(Serialize)]
struct TripResponse {
    id: String,
    name: String,
    destination: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
    currency: Option<String>,
    group_type: Option<String>,
    status: Option<String>,
    total_budget: Option<f64>,
    notes: Option<String>,
    created_at: String,
    updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    members: Option<Vec<MemberResponse>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expenses: Option<Vec<ExpenseResponse>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    settlements: Option<Vec<SettlementResponse>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    balances: Option<HashMap<String, f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    suggested_settlements: Option<Vec<SuggestedSettlementResponse>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    budget_vs_actual: Option<Vec<BudgetVsActualResponse>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    total_spent: Option<f64>,
}

#[derive(Serialize)]
struct MemberResponse {
    id: String,
    name: String,
    email: Option<String>,
    role: Option<String>,
}

#[derive(Serialize)]
struct ExpenseResponse {
    id: String,
    trip_member_id: String,
    payer: String,
    trip_category_id: Option<String>,
    category_name: Option<String>,
    amount: f64,
    description: Option<String>,
    expense_date: Option<String>,
    split_type: Option<String>,
    split_details: HashMap<String, serde_json::Value>,
}

#[derive(Serialize)]
struct SettlementResponse {
    id: String,
    from_trip_member_id: String,
    from_name: String,
    to_trip_member_id: String,
    to_name: String,
    amount: f64,
    settled_at: Option<String>,
    notes: Option<String>,
}

#[derive(Serialize)]
struct SuggestedSettlementResponse {
    from: String,
    to: String,
    amount_cents: i64,
}

#[derive(Serialize)]
struct BudgetVsActualResponse {
    category: CategoryResponse,
    budget: f64,
    spent: f64,
    remaining: f64,
}

#[derive(Serialize)]
struct CategoryResponse {
    id: String,
    trip_id: String,
    name: Option<String>,
    color: Option<String>,
    budget: Option<f64>,
    created_at: String,
    updated_at: String,
}

fn trip_json(t: &TripRow) -> TripResponse {
    TripResponse {
        id: t.id.clone(),
        name: t.name.clone(),
        destination: t.destination.clone(),
        start_date: t.start_date.clone(),
        end_date: t.end_date.clone(),
        currency: t.currency.clone(),
        group_type: t.group_type.clone(),
        status: t.status.clone(),
        total_budget: t.total_budget,
        notes: t.notes.clone(),
        created_at: t.created_at.clone(),
        updated_at: t.updated_at.clone(),
        members: None,
        expenses: None,
        settlements: None,
        balances: None,
        suggested_settlements: None,
        budget_vs_actual: None,
        total_spent: None,
    }
}

fn member_json(m: &MemberRow) -> MemberResponse {
    MemberResponse {
        id: m.id.clone(),
        name: m.name.clone(),
        email: m.email.clone(),
        role: m.role.clone(),
    }
}

fn parse_split_details(raw: Option<&str>) -> HashMap<String, serde_json::Value> {
    raw.and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default()
}

async fn member_names(db: &crate::db::DbPool, trip_id: &str) -> AppResult<HashMap<String, String>> {
    let rows = query_as::<_, (String, String)>("SELECT id, name FROM trip_members WHERE trip_id = ?")
        .bind(trip_id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;
    Ok(rows.into_iter().collect())
}

async fn expense_json(
    db: &crate::db::DbPool,
    e: ExpenseRow,
    names: &HashMap<String, String>,
) -> AppResult<ExpenseResponse> {
    let member_name = names.get(&e.trip_member_id).cloned().unwrap_or_default();
    let category_name = if let Some(cat_id) = &e.trip_category_id {
        query_as::<_, (Option<String>,)>("SELECT name FROM trip_categories WHERE id = ?")
            .bind(cat_id)
            .fetch_optional(db)
            .await
            .map_err(AppError::Database)?
            .and_then(|r| r.0)
    } else {
        None
    };
    Ok(ExpenseResponse {
        id: e.id,
        trip_member_id: e.trip_member_id,
        payer: member_name,
        trip_category_id: e.trip_category_id,
        category_name,
        amount: n(e.amount),
        description: e.description,
        expense_date: e.expense_date,
        split_type: e.split_type,
        split_details: parse_split_details(e.split_details.as_deref()),
    })
}

async fn settlement_json(
    db: &crate::db::DbPool,
    s: SettlementRow,
    names: &HashMap<String, String>,
) -> AppResult<SettlementResponse> {
    let from_id = s.from_trip_member_id.clone();
    let to_id = s.to_trip_member_id.clone();
    Ok(SettlementResponse {
        id: s.id,
        from_trip_member_id: from_id.clone(),
        from_name: names.get(&from_id).cloned().unwrap_or_default(),
        to_trip_member_id: to_id.clone(),
        to_name: names.get(&to_id).cloned().unwrap_or_default(),
        amount: n(s.amount),
        settled_at: s.settled_at,
        notes: s.notes,
    })
}

fn split_shares(e: &ExpenseRow, member_ids: &[String]) -> HashMap<String, i64> {
    let total_cents = (n(e.amount) * 100.0).round() as i64;
    let details = parse_split_details(e.split_details.as_deref());
    match e.split_type.as_deref() {
        Some("equal") => {
            if member_ids.is_empty() { return HashMap::new(); }
            let share = total_cents / member_ids.len() as i64;
            let remainder = total_cents % member_ids.len() as i64;
            let mut out = HashMap::new();
            for (i, id) in member_ids.iter().enumerate() {
                out.insert(id.clone(), share + if (i as i64) < remainder { 1 } else { 0 });
            }
            out
        }
        Some("percentage") => {
            if details.is_empty() { return HashMap::new(); }
            details.into_iter()
                .map(|(id, pct)| (id, (total_cents as f64 * pct.as_f64().unwrap_or(0.0) / 100.0).round() as i64))
                .collect()
        }
        Some("custom") => {
            if details.is_empty() { return HashMap::new(); }
            details.into_iter()
                .map(|(id, amt)| (id, (amt.as_f64().unwrap_or(0.0) * 100.0).round() as i64))
                .collect()
        }
        _ => HashMap::new(),
    }
}

async fn settlement_math(
    db: &crate::db::DbPool,
    trip_id: &str,
) -> AppResult<(HashMap<String, i64>, Vec<SuggestedSettlementResponse>)> {
    // Get members in insertion order (Rails iterates trip.trip_members for equal-split remainders)
    let member_rows = query_as::<_, (String,)>("SELECT id FROM trip_members WHERE trip_id = ? ORDER BY created_at, id")
        .bind(trip_id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;
    let member_ids: Vec<String> = member_rows.into_iter().map(|r| r.0).collect();

    let mut balances: HashMap<String, i64> = HashMap::new();
    for id in &member_ids { balances.insert(id.clone(), 0); }

    let expenses: Vec<ExpenseRow> = query_as("SELECT * FROM trip_expenses WHERE trip_id = ?")
        .bind(trip_id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;

    for e in expenses {
        let payer = e.trip_member_id.clone();
        let amount = e.amount;
        *balances.get_mut(&payer).unwrap() += (n(amount) * 100.0).round() as i64;
        for (id, share) in split_shares(&e, &member_ids) {
            *balances.get_mut(&id).unwrap() += share;
        }
    }

    let settlements: Vec<SettlementRow> = query_as("SELECT * FROM trip_settlements WHERE trip_id = ?")
        .bind(trip_id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;

    for s in settlements {
        let cents = (n(s.amount) * 100.0).round() as i64;
        *balances.get_mut(&s.from_trip_member_id).unwrap() += cents;
        *balances.get_mut(&s.to_trip_member_id).unwrap() -= cents;
    }

    let balances_for_return = balances.clone();
    let mut creditors: Vec<(String, i64)> = Vec::new();
    let mut debtors: Vec<(String, i64)> = Vec::new();
    for (member_id, balance) in balances {
        if balance == 0 { continue; }
        if balance > 0 {
            creditors.push((member_id, balance));
        } else {
            debtors.push((member_id, -balance));
        }
    }
    creditors.sort_by(|a, b| b.1.cmp(&a.1));
    debtors.sort_by(|a, b| b.1.cmp(&a.1));

    let mut suggested = Vec::new();
    let mut ci = 0;
    let mut di = 0;
    while ci < creditors.len() && di < debtors.len() {
        let creditor = &mut creditors[ci];
        let debtor = &mut debtors[di];
        let amount = creditor.1.min(debtor.1);
        suggested.push(SuggestedSettlementResponse {
            from: debtor.0.clone(),
            to: creditor.0.clone(),
            amount_cents: amount,
        });
        creditor.1 -= amount;
        debtor.1 -= amount;
        if creditor.1 == 0 { ci += 1; }
        if debtor.1 == 0 { di += 1; }
    }

    Ok((balances_for_return, suggested))
}

async fn find_trip(
    db: &crate::db::DbPool,
    trip_id: &str,
    user_id: &str,
) -> AppResult<Option<TripRow>> {
    let row: Option<TripRow> = query_as("SELECT * FROM trips WHERE id = ? AND user_id = ?")
        .bind(trip_id)
        .bind(user_id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;
    Ok(row)
}

async fn owned_trip(
    db: &crate::db::DbPool,
    trip_id: &str,
    user_id: &str,
) -> AppResult<Option<TripRow>> {
    find_trip(db, trip_id, user_id).await
}

#[derive(Deserialize)]
struct CreateTripBody {
    name: Option<String>,
    destination: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
    currency: Option<String>,
    group_type: Option<String>,
    status: Option<String>,
    total_budget: Option<serde_json::Value>,
    notes: Option<String>,
}

#[derive(Deserialize, Default)]
struct UpdateTripBody {
    name: Option<serde_json::Value>,
    destination: Option<serde_json::Value>,
    start_date: Option<serde_json::Value>,
    end_date: Option<serde_json::Value>,
    currency: Option<serde_json::Value>,
    group_type: Option<serde_json::Value>,
    status: Option<serde_json::Value>,
    total_budget: Option<serde_json::Value>,
    notes: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct CreateMemberBody {
    name: Option<String>,
    email: Option<String>,
}

#[derive(Deserialize)]
struct CreateExpenseBody {
    amount: Option<serde_json::Value>,
    description: Option<String>,
    trip_member_id: Option<String>,
    trip_category_id: Option<String>,
    expense_date: Option<String>,
    split_type: Option<String>,
    split_details: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct CreateSettlementBody {
    amount: Option<serde_json::Value>,
    from_trip_member_id: Option<String>,
    to_trip_member_id: Option<String>,
    notes: Option<String>,
}

pub async fn trips_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let rows = query_as("SELECT * FROM trips WHERE user_id = ? ORDER BY created_at DESC")
        .bind(user_id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;

    let out: Vec<_> = rows.iter().map(trip_json).collect();
    Ok(Response::from_json(&out)?)
}

pub async fn trips_create(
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

    let mut columns = vec!["name".to_string()];
    let mut values: Vec<Option<String>> = [name.to_string()].into_iter().map(Some).collect();

    for key in TRIP_KEYS {
        if *key == "name" { continue; }
        if let Some(v) = body.get(key) {
            columns.push(key.to_string());
            if *key == "total_budget" {
                if v.is_null() || v.as_str().map_or(true, |s| s.trim().is_empty()) {
                    values.push(None);
                } else {
                    values.push(Some(crate::util::require_num(v, key)?));
                }
            } else if v.is_null() {
                values.push(None);
            } else {
                values.push(Some(crate::util::require_str(v, key)?));
            }
        }
    }

    let placeholders = columns.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
    let sql = format!(
        "INSERT INTO trips (id, user_id, {}, created_at, updated_at) VALUES (?, ?, {}, ?, ?)",
        columns.join(", "), placeholders
    );
    let mut q = query(&sql).bind(&id).bind(user_id);
    for v in &values { q = q.bind(v); }
    q = q.bind(&now).bind(&now);
    q.execute(db).await.map_err(AppError::Database)?;

    // Trip#seed_default_categories (after_create)
    for (cat_name, color) in DEFAULT_CATEGORIES {
        query(
            "INSERT INTO trip_categories (id, trip_id, name, color, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(random_uuid())
        .bind(&id)
        .bind(cat_name)
        .bind(color)
        .bind(&now)
        .bind(&now)
        .execute(db)
        .await
        .map_err(AppError::Database)?;
    }

    let trip = find_trip(db, &id, user_id).await?.unwrap();
    Ok(Response::from_json(&trip_json(&trip))?.with_status(201))
}

pub async fn trips_show(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let trip = find_trip(db, &id, &user.id).await?;
    let Some(trip) = trip else { return Err(AppError::NotFound("Record not found".into())); };

    let (member_rows, expense_rows, settlement_rows, category_rows, total_row) = try_join!(
        query_as::<_, MemberRow>("SELECT * FROM trip_members WHERE trip_id = ? ORDER BY name")
            .bind(&trip.id)
            .fetch_all(db),
        query_as::<_, ExpenseRow>("SELECT * FROM trip_expenses WHERE trip_id = ? ORDER BY expense_date DESC")
            .bind(&trip.id)
            .fetch_all(db),
        query_as::<_, SettlementRow>("SELECT * FROM trip_settlements WHERE trip_id = ? ORDER BY created_at DESC")
            .bind(&trip.id)
            .fetch_all(db),
        query_as::<_, CategoryRow>("SELECT * FROM trip_categories WHERE trip_id = ? ORDER BY created_at, id")
            .bind(&trip.id)
            .fetch_all(db),
        query_as::<_, (Option<f64>,)>("SELECT COALESCE(SUM(amount), 0) AS total FROM trip_expenses WHERE trip_id = ?")
            .bind(&trip.id)
            .fetch_optional(db),
    )?;

    let names = member_names(db, &trip.id).await?;
    let (balances, suggested) = settlement_math(db, &trip.id).await?;

    let mut budget_vs_actual = Vec::new();
    for cat in category_rows {
        let spent_row: Option<(f64,)> = query_as(
            "SELECT COALESCE(SUM(amount), 0) AS spent FROM trip_expenses WHERE trip_id = ? AND trip_category_id = ?",
        )
        .bind(&trip.id)
        .bind(&cat.id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;

        let spent = spent_row.map(|r| r.0).unwrap_or(0.0);
        let budget = n(cat.budget);
        budget_vs_actual.push(BudgetVsActualResponse {
            category: CategoryResponse {
                id: cat.id,
                trip_id: cat.trip_id,
                name: cat.name,
                color: cat.color,
                budget: cat.budget,
                created_at: cat.created_at,
                updated_at: cat.updated_at,
            },
            budget,
            spent,
            remaining: budget - spent,
        });
    }

    let total = total_row.and_then(|r| r.0).unwrap_or(0.0);

    let mut response = trip_json(&trip);
    response.members = Some(member_rows.into_iter().map(|m| member_json(&m)).collect());
    response.expenses = Some(
        futures::future::try_join_all(
            expense_rows.into_iter().map(|e| expense_json(db, e, &names))
        ).await?
    );
    response.settlements = Some(
        futures::future::try_join_all(
            settlement_rows.into_iter().map(|s| settlement_json(db, s, &names))
        ).await?
    );
    response.balances = Some(balances.into_iter().map(|(k, v)| (k, v as f64 / 100.0)).collect());
    response.suggested_settlements = Some(suggested);
    response.budget_vs_actual = Some(budget_vs_actual);
    response.total_spent = Some(total);

    Ok(Response::from_json(&response)?)
}

pub async fn trips_update(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let trip = find_trip(db, &id, &user.id).await?;
    let Some(trip) = trip else { return Err(AppError::NotFound("Record not found".into())); };

    let body: serde_json::Value = req.json().await?;
    if let Some(name_val) = body.get("name") {
        if name_val.as_str().map_or(true, |s| s.trim().is_empty()) {
            return Err(AppError::ValidationFailed(vec!["Name can't be blank".into()]));
        }
    }

    let mut sets = Vec::new();
    let mut values: Vec<Option<String>> = Vec::new();
    for key in TRIP_KEYS {
        if let Some(v) = body.get(key) {
            sets.push(format!("{} = ?", key));
            if *key == "total_budget" {
                if v.is_null() || v.as_str().map_or(true, |s| s.trim().is_empty()) {
                    values.push(None);
                } else {
                    values.push(Some(crate::util::require_num(v, key)?));
                }
            } else if v.is_null() {
                values.push(None);
            } else {
                values.push(Some(crate::util::require_str(v, key)?));
            }
        }
    }
    if !sets.is_empty() {
        sets.push("updated_at = ?".to_string());
        values.push(Some(now_iso()));
        let sql = format!("UPDATE trips SET {} WHERE id = ?", sets.join(", "));
        let mut q = query(&sql);
        for v in &values { q = q.bind(v); }
        q = q.bind(&trip.id);
        q.execute(db).await.map_err(AppError::Database)?;
    }

    let fresh = find_trip(db, &trip.id, &user.id).await?.unwrap();
    Ok(Response::from_json(&trip_json(&fresh))?)
}

pub async fn trips_delete(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let trip = find_trip(db, &id, &user.id).await?;
    let Some(trip) = trip else { return Err(AppError::NotFound("Record not found".into())); };

    // Rails dependent: :destroy on all four associations
    query("DELETE FROM trip_expenses WHERE trip_id = ?").bind(&trip.id).execute(db).await.map_err(AppError::Database)?;
    query("DELETE FROM trip_settlements WHERE trip_id = ?").bind(&trip.id).execute(db).await.map_err(AppError::Database)?;
    query("DELETE FROM trip_members WHERE trip_id = ?").bind(&trip.id).execute(db).await.map_err(AppError::Database)?;
    query("DELETE FROM trip_categories WHERE trip_id = ?").bind(&trip.id).execute(db).await.map_err(AppError::Database)?;
    query("DELETE FROM trips WHERE id = ?").bind(&trip.id).execute(db).await.map_err(AppError::Database)?;

    Ok(Response::from_json(&serde_json::json!({}))?)
}

// ---------------------------------------------------------------------------
// /trips/:tripId/trip_members
// ---------------------------------------------------------------------------

pub async fn trip_members_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let trip_id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let trip = owned_trip(db, &trip_id, &user.id).await?;
    let Some(trip) = trip else { return Err(AppError::NotFound("Record not found".into())); };

    let rows = query_as::<_, MemberRow>("SELECT * FROM trip_members WHERE trip_id = ? ORDER BY name")
        .bind(&trip.id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;

    let out: Vec<_> = rows.into_iter().map(|m| member_json(&m)).collect();
    Ok(Response::from_json(&out)?)
}

pub async fn trip_members_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let trip_id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let trip = owned_trip(db, &trip_id, &user.id).await?;
    let Some(trip) = trip else { return Err(AppError::NotFound("Record not found".into())); };

    let body: serde_json::Value = req.json().await?;
    let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
    if name.is_empty() {
        return Err(AppError::ValidationFailed(vec!["Name can't be blank".into()]));
    }

    let duplicate = query_as::<_, (String,)>("SELECT id FROM trip_members WHERE trip_id = ? AND name = ?")
        .bind(&trip.id)
        .bind(name)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;
    if duplicate.is_some() {
        return Err(AppError::ValidationFailed(vec!["Name already added to this trip".into()]));
    }

    let now = now_iso();
    let id = random_uuid();
    query(
        "INSERT INTO trip_members (id, trip_id, name, email, added_at, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&trip.id)
    .bind(name)
    .bind(body.get("email").and_then(|v| v.as_str()))
    .bind(&now)
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    let row = query_as::<_, MemberRow>("SELECT * FROM trip_members WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?
        .unwrap();

    Ok(Response::from_json(&member_json(&row))?.with_status(201))
}

pub async fn trip_members_delete(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let trip_id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let member_id = req.path().split('/').nth(6).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let trip = owned_trip(db, &trip_id, &user.id).await?;
    let Some(trip) = trip else { return Err(AppError::NotFound("Record not found".into())); };

    let member = query_as::<_, (String,)>("SELECT id FROM trip_members WHERE id = ? AND trip_id = ?")
        .bind(&member_id)
        .bind(&trip.id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;
    if member.is_none() { return Err(AppError::NotFound("Record not found".into())); }

    // TripMember dependent: :destroy on paid expenses + settlements
    query("DELETE FROM trip_expenses WHERE trip_member_id = ? AND trip_id = ?")
        .bind(&member_id)
        .bind(&trip.id)
        .execute(db)
        .await
        .map_err(AppError::Database)?;
    query(
        "DELETE FROM trip_settlements WHERE trip_id = ? AND (from_trip_member_id = ? OR to_trip_member_id = ?)",
    )
    .bind(&trip.id)
    .bind(&member_id)
    .bind(&member_id)
    .execute(db)
    .await
    .map_err(AppError::Database)?;
    query("DELETE FROM trip_members WHERE id = ?").bind(&member_id).execute(db).await.map_err(AppError::Database)?;

    Ok(Response::from_json(&serde_json::json!({}))?)
}

// ---------------------------------------------------------------------------
// /trips/:tripId/trip_expenses
// ---------------------------------------------------------------------------

pub async fn trip_expenses_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let trip_id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let trip = owned_trip(db, &trip_id, &user.id).await?;
    let Some(trip) = trip else { return Err(AppError::NotFound("Record not found".into())); };

    let rows = query_as::<_, ExpenseRow>("SELECT * FROM trip_expenses WHERE trip_id = ? ORDER BY expense_date DESC")
        .bind(&trip.id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;

    let names = member_names(db, &trip.id).await?;
    let mut out = Vec::new();
    for e in rows {
        out.push(expense_json(db, e, &names).await?);
    }
    Ok(Response::from_json(&out)?)
}

pub async fn trip_expenses_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let trip_id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let trip = owned_trip(db, &trip_id, &user.id).await?;
    let Some(trip) = trip else { return Err(AppError::NotFound("Record not found".into())); };

    let body: serde_json::Value = req.json().await?;
    let amount = body.get("amount").and_then(|v| v.as_f64()).unwrap_or(0.0);
    if !amount.is_finite() || amount <= 0.0 {
        return Err(AppError::ValidationFailed(vec!["Amount must be greater than 0".into()]));
    }
    let description = body.get("description").and_then(|v| v.as_str()).unwrap_or("").trim();
    if description.is_empty() {
        return Err(AppError::ValidationFailed(vec!["Description can't be blank".into()]));
    }
    let split_type = body.get("split_type").and_then(|v| v.as_str()).unwrap_or("equal");
    if !["equal", "percentage", "custom"].contains(&split_type) {
        return Err(AppError::ValidationFailed(vec!["Split type is not included in the list".into()]));
    }
    let member_id = body.get("trip_member_id").and_then(|v| v.as_str()).unwrap_or("");
    let member_check = query_as::<_, (String,)>("SELECT id FROM trip_members WHERE id = ? AND trip_id = ?")
        .bind(member_id)
        .bind(&trip.id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;
    if member_check.is_none() {
        return Err(AppError::ValidationFailed(vec!["Trip member must exist".into()]));
    }

    let mut category_id: Option<String> = None;
    if let Some(cat_id) = body.get("trip_category_id").and_then(|v| v.as_str()) {
        if !cat_id.is_empty() {
            let cat_check = query_as::<_, (String,)>("SELECT id FROM trip_categories WHERE id = ? AND trip_id = ?")
                .bind(cat_id)
                .bind(&trip.id)
                .fetch_optional(db)
                .await
                .map_err(AppError::Database)?;
            if cat_check.is_none() {
                return Err(AppError::ValidationFailed(vec!["Trip category must exist".into()]));
            }
            category_id = Some(cat_id.to_string());
        }
    }

    let split_details = body.get("split_details").and_then(|v| v.as_object()).map(|o| serde_json::to_string(o).unwrap());

    let now = now_iso();
    let id = random_uuid();
    query(
        "INSERT INTO trip_expenses (id, trip_id, trip_member_id, trip_category_id, amount, description,
                                    expense_date, split_type, split_details, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&trip.id)
    .bind(member_id)
    .bind(category_id.as_deref())
    .bind(amount)
    .bind(description)
    .bind(body.get("expense_date").and_then(|v| v.as_str()))
    .bind(split_type)
    .bind(split_details.as_deref())
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    let row = query_as::<_, ExpenseRow>("SELECT * FROM trip_expenses WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?
        .unwrap();

    let names = member_names(db, &trip.id).await?;
    Ok(Response::from_json(&expense_json(db, row, &names).await?)?.with_status(201))
}

pub async fn trip_expenses_delete(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let trip_id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let expense_id = req.path().split('/').nth(6).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let trip = owned_trip(db, &trip_id, &user.id).await?;
    let Some(trip) = trip else { return Err(AppError::NotFound("Record not found".into())); };

    let expense = query_as::<_, (String,)>("SELECT id FROM trip_expenses WHERE id = ? AND trip_id = ?")
        .bind(&expense_id)
        .bind(&trip.id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?;
    if expense.is_none() { return Err(AppError::NotFound("Record not found".into())); }

    query("DELETE FROM trip_expenses WHERE id = ?").bind(&expense_id).execute(db).await.map_err(AppError::Database)?;

    Ok(Response::from_json(&serde_json::json!({}))?)
}

// ---------------------------------------------------------------------------
// /trips/:tripId/trip_settlements
// ---------------------------------------------------------------------------

pub async fn trip_settlements_index(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let trip_id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let trip = owned_trip(db, &trip_id, &user.id).await?;
    let Some(trip) = trip else { return Err(AppError::NotFound("Record not found".into())); };

    let rows = query_as::<_, SettlementRow>("SELECT * FROM trip_settlements WHERE trip_id = ? ORDER BY created_at DESC")
        .bind(&trip.id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;

    let names = member_names(db, &trip.id).await?;
    let mut out = Vec::new();
    for s in rows {
        out.push(settlement_json(db, s, &names).await?);
    }
    Ok(Response::from_json(&out)?)
}

pub async fn trip_settlements_create(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let trip_id = req.path().split('/').nth(4).unwrap_or("").to_string();
    let db = &ctx.data.db;

    let trip = owned_trip(db, &trip_id, &user.id).await?;
    let Some(trip) = trip else { return Err(AppError::NotFound("Record not found".into())); };

    let body: serde_json::Value = req.json().await?;
    let amount = body.get("amount").and_then(|v| v.as_f64()).unwrap_or(0.0);
    if !amount.is_finite() || amount <= 0.0 {
        return Err(AppError::ValidationFailed(vec!["Amount must be greater than 0".into()]));
    }
    let from_id = body.get("from_trip_member_id").and_then(|v| v.as_str()).unwrap_or("");
    let to_id = body.get("to_trip_member_id").and_then(|v| v.as_str()).unwrap_or("");
    let names = member_names(db, &trip.id).await?;
    if !names.contains_key(from_id) || !names.contains_key(to_id) {
        return Err(AppError::ValidationFailed(vec!["Trip member must exist".into()]));
    }

    let now = now_iso();
    let id = random_uuid();
    query(
        "INSERT INTO trip_settlements (id, trip_id, from_trip_member_id, to_trip_member_id,
                                       amount, settled_at, notes, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&trip.id)
    .bind(from_id)
    .bind(to_id)
    .bind(amount)
    .bind(&now)
    .bind(body.get("notes").and_then(|v| v.as_str()))
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    let row = query_as::<_, SettlementRow>("SELECT * FROM trip_settlements WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(AppError::Database)?
        .unwrap();

    Ok(Response::from_json(&settlement_json(db, row, &names).await?)?.with_status(201))
}