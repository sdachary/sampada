//! Dashboard routes — aggregates for the user's financial overview.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::crypto::random_uuid;
use crate::extractors::get_auth_user;
use crate::util::{num, round2, symbol_for, today_iso};
use serde::Serialize;
use sqlx::{query, query_as, Row};

#[derive(Serialize)]
pub struct DashboardResponse {
    pub total_debt: f64,
    pub total_investments: f64,
    pub total_cash: f64,
    pub monthly_expenses: f64,
    pub monthly_income: f64,
    pub monthly_emi: f64,
    pub net_worth: f64,
    pub debt_free_date: Option<String>,
    pub wealth_score: Option<f64>,
    pub portfolio_count: i64,
    pub debt_count: i64,
    pub sip_count: i64,
    pub unread_notifications: i64,
    pub base_currency: String,
    pub currency_symbol: &'static str,
    pub recent_snapshots: Vec<SnapshotEntry>,
}

#[derive(Serialize)]
pub struct SnapshotEntry {
    pub date: String,
    pub net_worth: f64,
    pub total_assets: f64,
    pub total_liabilities: f64,
    pub currency_code: Option<String>,
}

#[derive(Serialize)]
pub struct ProjectionEntry {
    pub month: i64,
    pub debt: f64,
    pub investments: f64,
    pub net_worth: f64,
}

#[derive(Serialize)]
pub struct ProjectionResponse {
    pub projection: Vec<ProjectionEntry>,
}

/// Monthly expenses SQL — mirrors the Rails CASE frequency logic.
const MONTHLY_EXPENSES_SQL: &str = r#"
    SUM(CASE frequency
          WHEN 'weekly' THEN amount * 4.33
          WHEN 'monthly' THEN amount
          WHEN 'quarterly' THEN amount / 3.0
          WHEN 'yearly' THEN amount / 12.0
          ELSE amount END)
"#;

/// Balance SQL — derives account balances from transactions (same as accounts module).
const BALANCE_SQL: &str = r#"
WITH movements AS (
  SELECT account_id AS id,
         SUM(CASE transaction_type
               WHEN 'income' THEN amount
               WHEN 'expense' THEN -amount
               WHEN 'transfer' THEN -amount
               ELSE 0 END) AS delta
    FROM transactions
   WHERE user_id = ? AND account_id IS NOT NULL
   GROUP BY account_id
  UNION ALL
  SELECT transfer_account_id AS id, SUM(amount) AS delta
    FROM transactions
   WHERE user_id = ? AND transfer_account_id IS NOT NULL AND transaction_type = 'transfer'
   GROUP BY transfer_account_id
)
SELECT a.id, a.name, a.account_type, a.currency_code, a.opening_balance,
       a.archived_at, a.created_at, a.updated_at,
       a.opening_balance + COALESCE(SUM(m.delta), 0) AS balance
  FROM accounts a
  LEFT JOIN movements m ON m.id = a.id
 WHERE a.user_id = ? AND a.archived_at IS NULL
 GROUP BY a.id
 ORDER BY a.created_at
"#;

#[derive(sqlx::FromRow)]
struct SumRow {
    total: Option<f64>,
    n: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct JourneyRow {
    zero_day_target: Option<String>,
    wealth_score: Option<f64>,
    monthly_sip_goal: Option<f64>,
}

#[derive(sqlx::FromRow)]
struct DebtRow {
    total: Option<f64>,
    n: Option<i64>,
    debt: Option<f64>,
    emi: Option<f64>,
}

#[derive(sqlx::FromRow)]
struct SnapshotRow {
    snapshot_date: String,
    net_worth: Option<f64>,
    total_assets: Option<f64>,
    total_liabilities: Option<f64>,
    currency_code: Option<String>,
}

#[derive(sqlx::FromRow)]
struct CashBalanceRow {
    balance: f64,
}

pub async fn dashboard_get(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;
    // Monthly expenses (recurring_expenses table + recurring monthly expense transactions from quick setup)
    let monthly_expenses: Option<SumRow> = query_as(&format!(
        "SELECT {MONTHLY_EXPENSES_SQL} AS total FROM recurring_expenses WHERE user_id = ? AND active = 1"
    ))
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    let recurring_expenses_total = monthly_expenses.and_then(|r| r.total).unwrap_or(0.0);
    let tx_expenses_row: Option<SumRow> = query_as(
        "SELECT COALESCE(SUM(amount), 0) AS total FROM transactions
         WHERE user_id = ? AND transaction_type = 'expense'
           AND recurring = 1 AND recurring_frequency = 'monthly'"
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    let tx_monthly_expenses = num(tx_expenses_row.and_then(|r| r.total));
    // max avoids double-counting if the same expense exists in both places
    let monthly_expenses = recurring_expenses_total.max(tx_monthly_expenses);

    // Parallel queries for the main dashboard - await immediately to avoid type inference issues
    let debt_row: Option<SumRow> = query_as(
        "SELECT COALESCE(SUM(amount - paid_amount), 0) AS total, COUNT(*) AS n
         FROM debts WHERE user_id = ? AND status = 'active'"
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    let debt_row = debt_row.and_then(|r| Some((r.total.unwrap_or(0.0), r.n.unwrap_or(0))));

    let investment_row: Option<SumRow> = query_as(
        "SELECT COALESCE(SUM(COALESCE(i.shares, 0) * COALESCE(i.current_price, 0)), 0) AS total
         FROM investments i JOIN portfolios p ON p.id = i.portfolio_id WHERE p.user_id = ?"
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    let investment_row = investment_row.and_then(|r| r.total);

    let portfolio_row: Option<SumRow> = query_as("SELECT COUNT(*) AS n FROM portfolios WHERE user_id = ?")
        .bind(user_id)
        .fetch_optional(db)
        .await?;
    let portfolio_row = portfolio_row.and_then(|r| r.n);

    let sip_row: Option<SumRow> = query_as(
        "SELECT COUNT(*) AS n FROM dividend_sips ds
         JOIN portfolios p ON p.id = ds.portfolio_id
         JOIN users u ON u.id = p.user_id
         WHERE u.id = ? AND ds.status = 'active'"
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    let sip_row = sip_row.and_then(|r| r.n);

    let unread_row: Option<SumRow> = query_as("SELECT COUNT(*) AS n FROM notifications WHERE user_id = ? AND read = 0")
        .bind(user_id)
        .fetch_optional(db)
        .await?;
    let unread_row = unread_row.and_then(|r| r.n);

    let journey_row: Option<JourneyRow> = query_as(
        "SELECT zero_day_target, wealth_score, monthly_sip_goal FROM journeys WHERE user_id = ? ORDER BY created_at ASC LIMIT 1"
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    let journey_row = journey_row.map(|r| (r.zero_day_target, r.wealth_score, r.monthly_sip_goal));

    // Cash balances (BALANCE_SQL)
    let cash_rows: Vec<CashBalanceRow> = query_as(BALANCE_SQL)
        .bind(user_id)
        .bind(user_id)
        .bind(user_id)
        .fetch_all(db)
        .await?;

    let total_debt = debt_row.map(|(t, _)| t).unwrap_or(0.0);
    let total_investments = investment_row.unwrap_or(0.0);
    let total_cash: f64 = cash_rows.iter().map(|r: &CashBalanceRow| r.balance).sum();
    let net_worth = total_investments + total_cash - total_debt;

    // Recent snapshots
    let snapshots: Vec<SnapshotRow> = query_as(
        "SELECT snapshot_date, net_worth, total_assets, total_liabilities, currency_code
         FROM net_worth_snapshots WHERE user_id = ? ORDER BY snapshot_date DESC LIMIT 12"
    )
    .bind(user_id)
    .fetch_all(db)
    .await?;

    let recent_snapshots: Vec<SnapshotEntry> = snapshots
        .into_iter()
        .map(|r: SnapshotRow| SnapshotEntry {
            date: r.snapshot_date,
            net_worth: r.net_worth.unwrap_or(0.0),
            total_assets: r.total_assets.unwrap_or(0.0),
            total_liabilities: r.total_liabilities.unwrap_or(0.0),
            currency_code: r.currency_code,
        })
        .collect();

    let income_row: Option<SumRow> = query_as(
        "SELECT COALESCE(SUM(amount), 0) AS total FROM transactions
         WHERE user_id = ? AND transaction_type = 'income'
           AND recurring = 1 AND recurring_frequency = 'monthly'"
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    let monthly_income = num(income_row.and_then(|r| r.total));

    let emi_row: Option<SumRow> = query_as(
        "SELECT COALESCE(SUM(COALESCE(emi_amount, 0)), 0) AS total
         FROM debts WHERE user_id = ? AND status = 'active'"
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    let monthly_emi = num(emi_row.and_then(|r| r.total));

    let base_currency = user.currency.clone().unwrap_or_else(|| "INR".to_string());
    let currency_symbol = crate::util::symbol_for(Some(&base_currency));

    let response = DashboardResponse {
        total_debt,
        total_investments,
        total_cash: round2(total_cash),
        monthly_expenses: round2(monthly_expenses),
        monthly_income: round2(monthly_income),
        monthly_emi: round2(monthly_emi),
        net_worth,
        debt_free_date: journey_row.as_ref().and_then(|(zd, _, _)| zd.clone()),
        wealth_score: journey_row.as_ref().and_then(|(_, ws, _)| *ws),
        portfolio_count: portfolio_row.unwrap_or(0),
        debt_count: debt_row.map(|(_, n)| n).unwrap_or(0),
        sip_count: sip_row.unwrap_or(0),
        unread_notifications: unread_row.unwrap_or(0),
        base_currency,
        currency_symbol,
        recent_snapshots,
    };

    Ok(Response::from_json(&response)?)
}

pub async fn dashboard_projection(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let journey_row: Option<JourneyRow> = query_as(
        "SELECT monthly_sip_goal FROM journeys WHERE user_id = ? ORDER BY created_at ASC LIMIT 1"
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?;

    let debts_row: Option<DebtRow> = query_as(
        "SELECT COALESCE(SUM(amount - paid_amount), 0) AS debt, COALESCE(SUM(emi_amount), 0) AS emi
         FROM debts WHERE user_id = ? AND status = 'active'"
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?;

    let monthly_sip = journey_row
        .as_ref()
        .and_then(|r: &JourneyRow| r.monthly_sip_goal)
        .unwrap_or(0.0);
    let total_debt = debts_row.as_ref().map(|r: &DebtRow| r.debt.unwrap_or(0.0)).unwrap_or(0.0);
    let monthly_emi = debts_row.as_ref().map(|r: &DebtRow| r.emi.unwrap_or(0.0)).unwrap_or(0.0);

    // 60-month projection
    let mut projection = Vec::with_capacity(60);
    for month in 1..=60 {
        let remaining_debt = (total_debt - monthly_emi * month as f64).max(0.0);
        let invested = monthly_sip * month as f64;
        projection.push(ProjectionEntry {
            month,
            debt: round2(remaining_debt),
            investments: round2(invested),
            net_worth: round2(invested - remaining_debt),
        });
    }

    let response = ProjectionResponse { projection };
    Ok(Response::from_json(&response)?)
}