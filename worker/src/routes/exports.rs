//! Exports routes — list formats/types, download CSV/JSON.
//! Ported from worker/src/api/exports.ts with Rails parity.

use worker::{Request, Response, RouteContext, Body};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::extractors::get_auth_user;
use crate::util::{n, num, bool_flag, today_iso};
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};
use std::collections::HashMap;

const FORMATS: &[&str] = &["csv", "json"];
const EXPORT_TYPES: &[&str] = &["debts", "accounts", "portfolios", "transactions", "net_worth"];

#[derive(Serialize)]
pub struct ExportFormatsResponse {
    formats: Vec<String>,
    types: Vec<String>,
}

type Row = HashMap<String, serde_json::Value>;

#[derive(sqlx::FromRow)]
struct DebtRow {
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
}

#[derive(sqlx::FromRow)]
struct PortfolioRow {
    id: String,
    name: String,
    goal: Option<String>,
    currency_code: String,
}

#[derive(sqlx::FromRow)]
struct InvestmentRow {
    symbol: Option<String>,
    shares: Option<f64>,
    current_price: Option<f64>,
}

#[derive(sqlx::FromRow)]
struct AccountRow {
    id: String,
    name: String,
    account_type: String,
    currency_code: String,
    opening_balance: Option<f64>,
    balance: Option<f64>,
}

#[derive(sqlx::FromRow)]
struct TransactionRow {
    transaction_date: String,
    description: String,
    amount: Option<f64>,
    currency_code: String,
    transaction_type: Option<String>,
    category: Option<String>,
    merchant: Option<String>,
    notes: Option<String>,
    recurring: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct SnapshotRow {
    snapshot_date: String,
    total_assets: Option<f64>,
    total_liabilities: Option<f64>,
    net_worth: Option<f64>,
    currency_code: String,
}

/// Ruby BigDecimal#to_s keeps ".0" on whole numbers (used in the investments
/// summary string inside the portfolio export).
fn decimal_str(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}.0", v)
    } else {
        v.to_string()
    }
}

fn csv_cell(v: &serde_json::Value) -> String {
    if v.is_null() { return String::new(); }
    let s = v.to_string();
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

fn generate_csv(rows: &[Row]) -> String {
    if rows.is_empty() { return "No data".to_string(); } // ExportService#generate_csv
    let headers: Vec<String> = rows[0].keys().cloned().collect();
    let mut lines = vec![headers.iter().map(|h| csv_cell(&serde_json::Value::String(h.clone()))).collect::<Vec<_>>().join(",")];
    for row in rows {
        lines.push(headers.iter().map(|h| csv_cell(row.get(h).unwrap_or(&serde_json::Value::Null))).collect::<Vec<_>>().join(","));
    }
    format!("{}\n", lines.join("\n"))
}

fn generate_json(rows: &[Row]) -> String {
    serde_json::to_string_pretty(rows).unwrap_or_else(|_| "[]".to_string())
}

async fn debts_rows(db: &crate::db::DbPool, user_id: &str) -> AppResult<Vec<Row>> {
    let rows = query_as::<_, DebtRow>("SELECT * FROM debts WHERE user_id = ? ORDER BY created_at DESC")
        .bind(user_id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;
    Ok(rows.into_iter().map(|d| {
        let mut map = Row::new();
        map.insert("name".to_string(), serde_json::Value::String(d.name));
        map.insert("category".to_string(), d.category.map(serde_json::Value::String).unwrap_or(serde_json::Value::Null));
        map.insert("amount".to_string(), serde_json::Value::Number(serde_json::Number::from_f64(n(d.amount)).unwrap()));
        map.insert("currency".to_string(), serde_json::Value::String(d.currency_code));
        map.insert("interest_rate".to_string(), d.interest_rate.map(|v| serde_json::Value::Number(serde_json::Number::from_f64(v).unwrap())).unwrap_or(serde_json::Value::Null));
        map.insert("emi_amount".to_string(), serde_json::Value::Number(serde_json::Number::from_f64(n(d.emi_amount)).unwrap()));
        map.insert("status".to_string(), d.status.map(serde_json::Value::String).unwrap_or(serde_json::Value::Null));
        map.insert("paid_amount".to_string(), serde_json::Value::Number(serde_json::Number::from_f64(n(d.paid_amount)).unwrap()));
        // Debt#remaining_amount is NOT clamped (unlike the debts API projection).
        map.insert("remaining".to_string(), serde_json::Value::Number(serde_json::Number::from_f64(n(d.amount) - n(d.paid_amount)).unwrap()));
        map.insert("started_at".to_string(), d.started_at.map(serde_json::Value::String).unwrap_or(serde_json::Value::Null));
        map.insert("due_date".to_string(), d.due_date.map(serde_json::Value::String).unwrap_or(serde_json::Value::Null));
        map
    }).collect())
}

async fn accounts_rows(db: &crate::db::DbPool, user_id: &str) -> AppResult<Vec<Row>> {
    // BALANCE_SQL from accounts.rs
    const BALANCE_SQL: &str = r#"
        SELECT
          a.id,
          a.name,
          a.account_type,
          a.currency_code,
          a.opening_balance,
          COALESCE(a.opening_balance, 0) + COALESCE(t.income, 0) - COALESCE(t.expense, 0) - COALESCE(t.transfer_out, 0) + COALESCE(t.transfer_in, 0) AS balance
        FROM accounts a
        LEFT JOIN (
          SELECT
            account_id,
            SUM(CASE WHEN transaction_type = 'income' THEN amount ELSE 0 END) AS income,
            SUM(CASE WHEN transaction_type = 'expense' THEN amount ELSE 0 END) AS expense,
            SUM(CASE WHEN transaction_type = 'transfer' AND amount < 0 THEN -amount ELSE 0 END) AS transfer_out,
            SUM(CASE WHEN transaction_type = 'transfer' AND amount > 0 THEN amount ELSE 0 END) AS transfer_in
          FROM transactions
          GROUP BY account_id
        ) t ON t.account_id = a.id
        WHERE a.user_id = ?
    "#;

    let rows = query_as::<_, AccountRow>(BALANCE_SQL)
        .bind(user_id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;
    Ok(rows.into_iter().map(|a| {
        let mut map = Row::new();
        map.insert("name".to_string(), serde_json::Value::String(a.name));
        map.insert("type".to_string(), serde_json::Value::String(a.account_type));
        map.insert("opening_balance".to_string(), serde_json::Value::Number(serde_json::Number::from_f64(n(a.opening_balance)).unwrap()));
        map.insert("balance".to_string(), serde_json::Value::Number(serde_json::Number::from_f64(n(a.balance)).unwrap()));
        map.insert("currency".to_string(), serde_json::Value::String(a.currency_code));
        map
    }).collect())
}

async fn portfolios_rows(db: &crate::db::DbPool, user_id: &str) -> AppResult<Vec<Row>> {
    let portfolios = query_as::<_, PortfolioRow>(
        "SELECT id, name, goal, currency_code FROM portfolios WHERE user_id = ? ORDER BY rowid",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let mut out = Vec::new();
    for p in portfolios {
        let invs = query_as::<_, InvestmentRow>(
            "SELECT symbol, shares, current_price FROM investments WHERE portfolio_id = ? ORDER BY rowid",
        )
        .bind(&p.id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;

        // Portfolio#total_value is computed from holdings, not the stored column.
        let total_value = invs.iter().fold(0.0, |sum, i| sum + n(i.shares) * n(i.current_price));

        let mut map = Row::new();
        map.insert("portfolio".to_string(), serde_json::Value::String(p.name));
        map.insert("goal".to_string(), p.goal.map(serde_json::Value::String).unwrap_or(serde_json::Value::Null));
        map.insert("total_value".to_string(), serde_json::Value::Number(serde_json::Number::from_f64(total_value).unwrap()));
        map.insert("currency".to_string(), serde_json::Value::String(p.currency_code));

        let investments_str = invs.iter().map(|i| {
            format!(
                "{} ({}{} shares @ {}{})",
                i.symbol.clone().unwrap_or_default(),
                if i.shares.is_some() { decimal_str(n(i.shares)) } else { String::new() },
                if i.shares.is_some() { " " } else { "" },
                if i.current_price.is_some() { decimal_str(n(i.current_price)) } else { String::new() },
                if i.current_price.is_some() { "" } else { "" },
            )
        }).collect::<Vec<_>>().join("; ");
        map.insert("investments".to_string(), serde_json::Value::String(investments_str));

        out.push(map);
    }
    Ok(out)
}

async fn transactions_rows(
    db: &crate::db::DbPool,
    user_id: &str,
    start_date: Option<String>,
    end_date: Option<String>,
) -> AppResult<Vec<Row>> {
    let mut clauses = vec!["t.user_id = ?".to_string()];
    let mut params: Vec<String> = vec![user_id.to_string()];

    if let Some(sd) = start_date {
        clauses.push("t.transaction_date >= ?".to_string());
        params.push(sd);
    }
    if let Some(ed) = end_date {
        clauses.push("t.transaction_date <= ?".to_string());
        params.push(ed);
    }

    let sql = format!(
        "SELECT t.transaction_date, t.description, t.amount, t.currency_code, t.transaction_type,
                bc.name AS category, t.merchant, t.notes, t.recurring
         FROM transactions t
         LEFT JOIN budget_categories bc ON bc.id = t.budget_category_id
         WHERE {}
         ORDER BY t.transaction_date DESC",
        clauses.join(" AND ")
    );

    let mut q = query_as::<_, TransactionRow>(&sql);
    for p in params { q = q.bind(p); }

    let rows = q.fetch_all(db).await.map_err(AppError::Database)?;
    Ok(rows.into_iter().map(|t| {
        let mut map = Row::new();
        map.insert("date".to_string(), serde_json::Value::String(t.transaction_date));
        map.insert("description".to_string(), serde_json::Value::String(t.description));
        map.insert("amount".to_string(), serde_json::Value::Number(serde_json::Number::from_f64(n(t.amount)).unwrap()));
        map.insert("currency".to_string(), serde_json::Value::String(t.currency_code));
        map.insert("type".to_string(), t.transaction_type.map(serde_json::Value::String).unwrap_or(serde_json::Value::Null));
        map.insert("category".to_string(), t.category.map(serde_json::Value::String).unwrap_or(serde_json::Value::Null));
        map.insert("merchant".to_string(), t.merchant.map(serde_json::Value::String).unwrap_or(serde_json::Value::Null));
        map.insert("notes".to_string(), t.notes.map(serde_json::Value::String).unwrap_or(serde_json::Value::Null));
        map.insert("recurring".to_string(), t.recurring.map(|v| serde_json::Value::Bool(bool_flag(Some(v)))).unwrap_or(serde_json::Value::Null));
        map
    }).collect())
}

async fn net_worth_rows(db: &crate::db::DbPool, user_id: &str) -> AppResult<Vec<Row>> {
    // NetWorthSnapshot.ordered = snapshot_date ASC.
    let rows = query_as::<_, SnapshotRow>(
        "SELECT * FROM net_worth_snapshots WHERE user_id = ? ORDER BY snapshot_date ASC",
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;
    Ok(rows.into_iter().map(|s| {
        let mut map = Row::new();
        map.insert("date".to_string(), serde_json::Value::String(s.snapshot_date));
        map.insert("total_assets".to_string(), serde_json::Value::Number(serde_json::Number::from_f64(n(s.total_assets)).unwrap()));
        map.insert("total_liabilities".to_string(), serde_json::Value::Number(serde_json::Number::from_f64(n(s.total_liabilities)).unwrap()));
        map.insert("net_worth".to_string(), serde_json::Value::Number(serde_json::Number::from_f64(n(s.net_worth)).unwrap()));
        map.insert("currency".to_string(), serde_json::Value::String(s.currency_code));
        map
    }).collect())
}

pub async fn exports_formats(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let _user = get_auth_user(&req, &ctx.data).await?;
    Ok(Response::from_json(&ExportFormatsResponse {
        formats: FORMATS.iter().map(|s| s.to_string()).collect(),
        types: EXPORT_TYPES.iter().map(|s| s.to_string()).collect(),
    })?)
}

pub async fn exports_download(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let user = get_auth_user(&req, &ctx.data).await?;
    let user_id = &user.id;
    let db = &ctx.data.db;

    let path_str = req.path();
    let path_parts: Vec<&str> = path_str.split('/').collect();
    let export_type = path_parts.get(4).copied().unwrap_or("");
    if !EXPORT_TYPES.contains(&export_type) {
        return Err(AppError::NotFound("Export type not found".into()));
    }

    // Parse query parameters
    let query_params: HashMap<String, String> = req.query().unwrap_or_default();
    let format = if query_params.get("format").map(|s| s.as_str()) == Some("json") { "json" } else { "csv" };
    let filename = format!("{}_{}.{}", export_type, today_iso(), format);

    let rows = match export_type {
        "debts" => debts_rows(db, user_id).await?,
        "accounts" => accounts_rows(db, user_id).await?,
        "portfolios" => portfolios_rows(db, user_id).await?,
        "transactions" => {
            let start_date = query_params.get("start_date").cloned();
            let end_date = query_params.get("end_date").cloned();
            transactions_rows(db, user_id, start_date, end_date).await?
        }
        _ => net_worth_rows(db, user_id).await?,
    };

    let body = if format == "csv" { generate_csv(&rows) } else { generate_json(&rows) };
    let content_type = if format == "csv" { "text/csv; charset=utf-8" } else { "application/json; charset=utf-8" };

    let mut resp = Response::ok(body)?;
    resp.headers_mut().set("Content-Type", content_type).ok();
    resp.headers_mut().set("Content-Disposition", &format!("attachment; filename=\"{}\"", filename)).ok();
    Ok(resp)
}