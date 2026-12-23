//! DPDP (Data Protection & Digital Privacy) routes — consent, erasure,
//! cancellation, full export, grievances.
//! Ported from worker/src/api/dpdp.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::crypto::{random_uuid, sha256_hex};
use crate::util::{now_iso, bool_flag};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as, Row};
use std::collections::HashMap;

const FEATURES: &[&str] = &["financial_tracking", "trip_data", "email_updates", "marketing"];
const GRIEVANCE_TYPES: &[&str] = &["access", "correction", "erasure", "consent", "breach", "marketing", "other"];
const CANCEL_WINDOW_MS: i64 = 48 * 60 * 60 * 1000;

#[derive(Serialize)]
pub struct ConsentResponse {
    consent: HashMap<String, bool>,
}

#[derive(Deserialize)]
struct ConsentBody {
    feature: Option<String>,
    granted: Option<serde_json::Value>,
}

#[derive(Serialize)]
struct ConsentRecordResponse {
    id: String,
    created_at: String,
    feature: String,
    granted: bool,
    granted_at: String,
    ip_address: Option<String>,
    revoked_at: Option<String>,
    updated_at: String,
    user_agent: Option<String>,
    user_id: String,
}

#[derive(Serialize)]
pub struct ErasureResponse {
    success: bool,
    message: String,
    cancel_token: String,
    scheduled_for: String,
}

#[derive(Deserialize)]
struct ErasureBody {
    export_data: Option<serde_json::Value>,
    notes: Option<String>,
}

#[derive(Serialize)]
pub struct DeletionRequestResponse {
    deletion_requests: Vec<DeletionRequestItem>,
}

#[derive(Serialize)]
struct DeletionRequestItem {
    id: String,
    status: String,
    cancel_token: String,
    scheduled_for: String,
    created_at: String,
}

#[derive(Deserialize)]
struct CancelDeletionBody {
    cancel_token: Option<String>,
}

#[derive(Serialize)]
pub struct FullExportResponse {
    exported_at: String,
    user: UserExport,
    consent_records: Vec<ConsentRecordExport>,
    deletion_requests: Vec<DeletionRequestExport>,
    debts: Vec<serde_json::Value>,
    accounts: Vec<serde_json::Value>,
    portfolios: Vec<PortfolioExport>,
    journeys: Vec<serde_json::Value>,
    net_worth_snapshots: Vec<serde_json::Value>,
    recurring_expenses: Vec<serde_json::Value>,
    transactions: Vec<serde_json::Value>,
    budgets: Vec<serde_json::Value>,
    trips: Vec<serde_json::Value>,
    conversations: Vec<ConversationExport>,
    grievances: Vec<serde_json::Value>,
}

#[derive(Serialize)]
struct UserExport {
    id: String,
    email: Option<String>,
    first_name: Option<String>,
    last_name: Option<String>,
    currency: Option<String>,
    locale: Option<String>,
    timezone: Option<String>,
    onboarded: Option<bool>,
    created_at: Option<String>,
    updated_at: Option<String>,
}

#[derive(Serialize)]
struct ConsentRecordExport {
    feature: String,
    granted: Option<bool>,
    granted_at: Option<String>,
    revoked_at: Option<String>,
}

#[derive(Serialize)]
struct DeletionRequestExport {
    status: String,
    scheduled_for: String,
    created_at: String,
}

#[derive(Serialize)]
struct PortfolioExport {
    #[serde(flatten)]
    base: serde_json::Value,
    investments: Vec<serde_json::Value>,
}

#[derive(Serialize)]
struct ConversationExport {
    id: String,
    title: Option<String>,
    messages: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct GrievanceBody {
    grievance_type: Option<String>,
    description: Option<String>,
    name: Option<String>,
    email: Option<String>,
    phone: Option<String>,
}

#[derive(Serialize)]
pub struct GrievanceResponse {
    success: bool,
    reference_number: String,
    status: String,
    expected_response: String,
    expected_resolution: String,
    message: String,
}

fn present(v: Option<&serde_json::Value>) -> Option<String> {
    v.and_then(|val| {
        let s = val.as_str().unwrap_or("");
        if s.trim().is_empty() { None } else { Some(s.to_string()) }
    })
}

// Minimal structs for full export queries
#[derive(sqlx::FromRow, Serialize)]
struct UserRow {
    id: String,
    email: Option<String>,
    first_name: Option<String>,
    last_name: Option<String>,
    currency: Option<String>,
    locale: Option<String>,
    timezone: Option<String>,
    onboarded: Option<i64>,
    created_at: Option<String>,
    updated_at: Option<String>,
}

#[derive(sqlx::FromRow, Serialize)]
struct ConsentRecordRow {
    feature: String,
    granted: Option<i64>,
    granted_at: Option<String>,
    revoked_at: Option<String>,
}

#[derive(sqlx::FromRow, Serialize)]
struct DeletionRequestRow {
    status: String,
    scheduled_for: String,
    created_at: String,
}

#[derive(sqlx::FromRow, Serialize)]
struct DebtRow {
    id: String,
    user_id: String,
    household_id: Option<String>,
    name: String,
    category: Option<String>,
    amount: Option<f64>,
    currency_code: String,
    interest_rate: Option<f64>,
    emi_amount: Option<f64>,
    status: Option<String>,
    paid_amount: Option<f64>,
    started_at: Option<String>,
    due_date: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(sqlx::FromRow, Serialize)]
struct AccountRow {
    id: String,
    user_id: String,
    household_id: Option<String>,
    name: String,
    account_type: String,
    currency_code: String,
    opening_balance: Option<f64>,
    balance: Option<f64>,
    created_at: String,
    updated_at: String,
}

#[derive(sqlx::FromRow, Serialize)]
struct PortfolioRow {
    id: String,
    user_id: String,
    household_id: Option<String>,
    name: String,
    goal: Option<String>,
    risk_tolerance: Option<f64>,
    currency_code: String,
    target_allocation: Option<String>,
    current_allocation: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(sqlx::FromRow, Serialize)]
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
    sector_id: Option<String>,
    currency_code: String,
    instrument_sub_type: Option<String>,
    rebalance_settings: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(sqlx::FromRow, Serialize)]
struct JourneyRow {
    id: String,
    user_id: String,
    title: String,
    description: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(sqlx::FromRow, Serialize)]
struct NetWorthSnapshotRow {
    id: String,
    user_id: String,
    snapshot_date: String,
    total_assets: Option<f64>,
    total_liabilities: Option<f64>,
    net_worth: Option<f64>,
    currency_code: String,
    created_at: String,
    updated_at: String,
}

#[derive(sqlx::FromRow, Serialize)]
struct RecurringExpenseRow {
    id: String,
    user_id: String,
    household_id: Option<String>,
    name: String,
    amount: Option<f64>,
    frequency: String,
    next_due_date: Option<String>,
    category: Option<String>,
    auto_debit: Option<i64>,
    active: Option<i64>,
    notes: Option<String>,
    currency_code: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(sqlx::FromRow, Serialize)]
struct TransactionRow {
    id: String,
    user_id: String,
    household_id: Option<String>,
    description: String,
    amount: Option<f64>,
    currency_code: String,
    transaction_type: Option<String>,
    transaction_date: String,
    budget_category_id: Option<String>,
    merchant: Option<String>,
    notes: Option<String>,
    recurring: Option<i64>,
    created_at: String,
    updated_at: String,
}

#[derive(sqlx::FromRow, Serialize)]
struct BudgetRow {
    id: String,
    user_id: String,
    household_id: Option<String>,
    name: String,
    amount: Option<f64>,
    period: String,
    category_id: Option<String>,
    currency_code: String,
    rollover: Option<i64>,
    created_at: String,
    updated_at: String,
}

#[derive(sqlx::FromRow, Serialize)]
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

#[derive(sqlx::FromRow, Serialize)]
struct GrievanceRow {
    id: String,
    user_id: String,
    name: String,
    email: String,
    phone: Option<String>,
    grievance_type: String,
    description: String,
    acknowledged_at: Option<String>,
    reference_number: String,
    status: String,
    created_at: String,
    updated_at: String,
}

#[derive(sqlx::FromRow, Serialize)]
struct ConversationRow {
    id: String,
    user_id: String,
    title: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(sqlx::FromRow, Serialize)]
struct MessageRow {
    id: String,
    conversation_id: String,
    role: String,
    content: String,
    created_at: String,
}

pub async fn dpdp_consent_get(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let rows = query_as::<_, (String,)>(
        "SELECT feature FROM consent_records WHERE user_id = ? AND granted = 1 AND revoked_at IS NULL",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let granted: std::collections::HashSet<String> = rows.into_iter().map(|r| r.0).collect();
    let mut status = HashMap::new();
    for feature in FEATURES {
        status.insert(feature.to_string(), granted.contains(*feature));
    }

    Ok(Response::from_json(&ConsentResponse { consent: status })?)
}

pub async fn dpdp_consent_post(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let feature = body.get("feature").and_then(|v| v.as_str());
    let raw = body.get("granted");

    let mut errs = Vec::new();
    if feature.is_none() || !FEATURES.contains(&feature.unwrap()) {
        errs.push("Feature is not included in the list".into());
    }
    let granted_bool = match raw {
        Some(v) if v.is_boolean() => Some(v.as_bool().unwrap()),
        Some(v) if v.is_number() => Some(v.as_i64().unwrap() != 0),
        _ => None,
    };
    if granted_bool.is_none() {
        errs.push("Granted is not included in the list".into());
    }
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }
    let granted = granted_bool.unwrap();

    let now = now_iso();
    // Withdrawal: close open grants so the `active` scope stops reporting the feature
    if !granted {
        query(
            "UPDATE consent_records SET revoked_at = ?, updated_at = ? WHERE user_id = ? AND feature = ? AND granted = 1 AND revoked_at IS NULL",
        )
        .bind(&now)
        .bind(&now)
        .bind(user_id)
        .bind(feature.unwrap())
        .execute(db)
        .await
        .map_err(AppError::Database)?;
    }

    let ip_address = req.headers().get("cf-connecting-ip")
        .ok()
        .flatten()
        .or_else(|| req.headers().get("x-forwarded-for").ok().flatten()
            .and_then(|v| v.split(',').next().map(|s| s.trim().to_string())));
    let user_agent = req.headers().get("User-Agent").ok().flatten();
    let id = random_uuid();

    query(
        "INSERT INTO consent_records (id, user_id, feature, granted, granted_at, ip_address, user_agent, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(user_id)
    .bind(feature.unwrap())
    .bind(if granted { 1 } else { 0 })
    .bind(&now)
    .bind(ip_address.as_deref())
    .bind(user_agent.as_deref())
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    Ok(Response::from_json(&ConsentRecordResponse {
        id,
        created_at: now.clone(),
        feature: feature.unwrap().to_string(),
        granted,
        granted_at: now.clone(),
        ip_address,
        revoked_at: None,
        updated_at: now,
        user_agent,
        user_id: user_id.clone(),
    })?)
}

pub async fn dpdp_erasure_post(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let pending = query_as::<_, (String,)>(
        "SELECT id FROM deletion_requests WHERE user_id = ? AND status = 'pending'",
    )
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;
    if pending.is_some() {
        return Err(AppError::Conflict("A deletion request is already pending".into()));
    }

    let body: serde_json::Value = req.json().await?;
    // params.fetch(:export_data, true): a present nil stays nil, a missing key defaults true.
    let export_data = match body.get("export_data") {
        Some(v) if v.is_null() => None,
        Some(v) => Some(if bool_flag(v.as_i64()) { 1 } else { 0 }),
        None => Some(1),
    };
    let notes = body.get("notes").and_then(|v| v.as_str());

    let token = random_uuid();
    let now = now_iso();
    let scheduled_for = chrono::Utc::now()
        .checked_add_signed(chrono::Duration::milliseconds(CANCEL_WINDOW_MS))
        .unwrap()
        .to_rfc3339();

    query(
        "INSERT INTO deletion_requests (id, user_id, cancel_token, export_data, notes, scheduled_for, status, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, 'pending', ?, ?)",
    )
    .bind(random_uuid())
    .bind(user_id)
    .bind(&sha256_hex(&token))
    .bind(export_data)
    .bind(notes)
    .bind(&scheduled_for)
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    Ok(Response::from_json(&ErasureResponse {
        success: true,
        message: "Deletion request submitted. You have 48 hours to cancel.".into(),
        cancel_token: token,
        scheduled_for,
    })?)
}

pub async fn dpdp_deletion_requests_get(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let rows = query_as::<_, (String, String, String, String, String)>(
        "SELECT id, status, cancel_token, scheduled_for, created_at FROM deletion_requests WHERE user_id = ? AND status = 'pending' ORDER BY created_at DESC",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let out: Vec<_> = rows.into_iter().map(|r| DeletionRequestItem {
        id: r.0,
        status: r.1,
        cancel_token: r.2,
        scheduled_for: r.3,
        created_at: r.4,
    }).collect();

    Ok(Response::from_json(&DeletionRequestResponse { deletion_requests: out })?)
}

pub async fn dpdp_cancel_deletion_post(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let token = present(body.get("cancel_token")).unwrap_or_default();
    let hash = sha256_hex(&token);

    let row = query_as::<_, (String,)>(
        "SELECT id FROM deletion_requests WHERE user_id = ? AND status = 'pending' AND (cancel_token = ? OR cancel_token = ?)",
    )
    .bind(user_id)
    .bind(&hash)
    .bind(&token)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    if row.is_none() {
        return Err(AppError::NotFound("Record not found".into()));
    }

    query("UPDATE deletion_requests SET status = 'cancelled', updated_at = ? WHERE id = ?")
        .bind(now_iso())
        .bind(&row.unwrap().0)
        .execute(db)
        .await
        .map_err(AppError::Database)?;

    Ok(Response::from_json(&serde_json::json!({
        "success": true,
        "message": "Deletion request cancelled.",
    }))?)
}

pub async fn dpdp_full_export_post(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    // Fetch user
    let user_row: Option<UserRow> = query_as(
        "SELECT id, email, first_name, last_name, currency, locale, timezone, onboarded, created_at, updated_at FROM users WHERE id = ?",
    )
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;

    // Fetch all data using concrete types
    let consent_rows: Vec<ConsentRecordRow> = query_as(
        "SELECT feature, granted, granted_at, revoked_at FROM consent_records WHERE user_id = ? ORDER BY created_at DESC",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let deletion_rows: Vec<DeletionRequestRow> = query_as(
        "SELECT status, scheduled_for, created_at FROM deletion_requests WHERE user_id = ? ORDER BY created_at DESC",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let debt_rows: Vec<DebtRow> = query_as(
        "SELECT * FROM debts WHERE user_id = ? ORDER BY created_at DESC",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let account_rows: Vec<AccountRow> = query_as(
        "SELECT * FROM accounts WHERE user_id = ? ORDER BY created_at DESC",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let portfolio_rows: Vec<PortfolioRow> = query_as(
        "SELECT * FROM portfolios WHERE user_id = ? ORDER BY created_at DESC",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let journey_rows: Vec<JourneyRow> = query_as(
        "SELECT * FROM journeys WHERE user_id = ? ORDER BY created_at DESC",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let snapshot_rows: Vec<NetWorthSnapshotRow> = query_as(
        "SELECT * FROM net_worth_snapshots WHERE user_id = ? ORDER BY snapshot_date DESC",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let recurring_rows: Vec<RecurringExpenseRow> = query_as(
        "SELECT * FROM recurring_expenses WHERE user_id = ? ORDER BY created_at DESC",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let transaction_rows: Vec<TransactionRow> = query_as(
        "SELECT * FROM transactions WHERE user_id = ? ORDER BY transaction_date DESC",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let budget_rows: Vec<BudgetRow> = query_as(
        "SELECT * FROM budgets WHERE user_id = ? ORDER BY created_at DESC",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let trip_rows: Vec<TripRow> = query_as(
        "SELECT * FROM trips WHERE user_id = ? ORDER BY created_at DESC",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let grievance_rows: Vec<GrievanceRow> = query_as(
        "SELECT * FROM grievances WHERE user_id = ? ORDER BY created_at DESC",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    // Load investments for each portfolio
    let mut portfolio_exports: Vec<PortfolioExport> = Vec::new();
    for p in portfolio_rows {
        let invs: Vec<InvestmentRow> = query_as(
            "SELECT * FROM investments WHERE portfolio_id = ? ORDER BY rowid",
        )
        .bind(&p.id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;

        let base = serde_json::to_value(&p).unwrap_or(serde_json::Value::Null);
        let investments: Vec<serde_json::Value> = invs.into_iter().map(|i| serde_json::to_value(i).unwrap_or(serde_json::Value::Null)).collect();
        portfolio_exports.push(PortfolioExport { base, investments });
    }

    // Load conversations with messages
    let conv_rows: Vec<ConversationRow> = query_as(
        "SELECT id, title FROM conversations WHERE user_id = ? ORDER BY created_at DESC",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let mut conversations = Vec::new();
    for conv in conv_rows {
        let msgs: Vec<MessageRow> = query_as(
            "SELECT role, content, created_at FROM messages WHERE conversation_id = ? ORDER BY created_at ASC",
        )
        .bind(&conv.id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;
        let msg_values: Vec<serde_json::Value> = msgs.into_iter().map(|m| serde_json::to_value(m).unwrap_or(serde_json::Value::Null)).collect();
        conversations.push(ConversationExport {
            id: conv.id,
            title: conv.title,
            messages: msg_values,
        });
    }

    // Convert bool fields (D1 stores as 0/1)
    let mut recurring_rows = recurring_rows;
    for row in &mut recurring_rows {
        row.active = row.active.map(|v| if v == 1 { 1 } else { 0 });
        row.auto_debit = row.auto_debit.map(|v| if v == 1 { 1 } else { 0 });
    }
    let mut transaction_rows = transaction_rows;
    for row in &mut transaction_rows {
        row.recurring = row.recurring.map(|v| if v == 1 { 1 } else { 0 });
    }

    // Convert rows to JSON values for response
    fn to_json<T: Serialize>(rows: Vec<T>) -> Vec<serde_json::Value> {
        rows.into_iter().map(|r| serde_json::to_value(r).unwrap_or(serde_json::Value::Null)).collect()
    };

    Ok(Response::from_json(&FullExportResponse {
        exported_at: now_iso(),
        user: UserExport {
            id: user_row.as_ref().map(|u| u.id.clone()).unwrap_or_else(|| user_id.clone()),
            email: user_row.as_ref().and_then(|u| u.email.clone()),
            first_name: user_row.as_ref().and_then(|u| u.first_name.clone()),
            last_name: user_row.as_ref().and_then(|u| u.last_name.clone()),
            currency: user_row.as_ref().and_then(|u| u.currency.clone()),
            locale: user_row.as_ref().and_then(|u| u.locale.clone()),
            timezone: user_row.as_ref().and_then(|u| u.timezone.clone()),
            onboarded: user_row.as_ref().and_then(|u| u.onboarded.map(|v| v == 1)),
            created_at: user_row.as_ref().and_then(|u| u.created_at.clone()),
            updated_at: user_row.as_ref().and_then(|u| u.updated_at.clone()),
        },
        consent_records: consent_rows.into_iter().map(|r| ConsentRecordExport {
            feature: r.feature,
            granted: r.granted.map(|v| v == 1),
            granted_at: r.granted_at,
            revoked_at: r.revoked_at,
        }).collect(),
        deletion_requests: deletion_rows.into_iter().map(|r| DeletionRequestExport {
            status: r.status,
            scheduled_for: r.scheduled_for,
            created_at: r.created_at,
        }).collect(),
        debts: to_json(debt_rows),
        accounts: to_json(account_rows),
        portfolios: portfolio_exports,
        journeys: to_json(journey_rows),
        net_worth_snapshots: to_json(snapshot_rows),
        recurring_expenses: to_json(recurring_rows),
        transactions: to_json(transaction_rows),
        budgets: to_json(budget_rows),
        trips: to_json(trip_rows),
        conversations,
        grievances: to_json(grievance_rows),
    })?)
}

pub async fn dpdp_grievance_post(
    mut req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let body: serde_json::Value = req.json().await?;
    let grievance_type: String = present(body.get("grievance_type")).unwrap_or_default();
    let description: String = present(body.get("description")).unwrap_or_default();

    let mut errs = Vec::new();
    if grievance_type.is_empty() {
        errs.push("Grievance type can't be blank".into());
    } else if !GRIEVANCE_TYPES.contains(&grievance_type.as_str()) {
        errs.push("Grievance type is not included in the list".into());
    }
    if description.is_empty() {
        errs.push("Description can't be blank".into());
    }
    if !errs.is_empty() {
        return Err(AppError::ValidationFailed(errs));
    }

    let account_name = [user.first_name.clone(), user.last_name.clone()]
        .into_iter()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string();
    let name: String = present(body.get("name")).unwrap_or_else(|| if account_name.is_empty() { user.email.clone() } else { account_name });
    let email: String = present(body.get("email")).unwrap_or(user.email);
    let phone: Option<String> = present(body.get("phone"));
    let now = now_iso();

    // GRF-<YYYYMM>-<8 uppercase hex> (SecureRandom.hex(4).upcase in Rails)
    let reference_number = format!(
        "GRF-{}-{}",
        now[0..7].replace('-', ""),
        random_uuid().replace('-', "").to_uppercase()[..8].to_string()
    );

    query(
        "INSERT INTO grievances (id, user_id, name, email, phone, grievance_type, description,
           acknowledged_at, reference_number, status, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'received', ?, ?)",
    )
    .bind(random_uuid())
    .bind(user_id)
    .bind(&name)
    .bind(&email)
    .bind(phone.as_deref())
    .bind(&grievance_type)
    .bind(&description)
    .bind(&now)
    .bind(&reference_number)
    .bind(&now)
    .bind(&now)
    .execute(db)
    .await
    .map_err(AppError::Database)?;

    Ok(Response::from_json(&GrievanceResponse {
        success: true,
        reference_number,
        status: "received".into(),
        expected_response: "72 hours".into(),
        expected_resolution: "90 days".into(),
        message: "Grievance received. We will respond within 72 hours.".into(),
    })?)
}