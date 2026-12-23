//! Net worth — ONE implementation of the snapshot, shared by the nightly job
//! and the inline snapshot the journey page creates.
//! Ported from networth.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::crypto::random_uuid;
use crate::util::{now_iso, round4};
use crate::routes::data::convert_amount;
use crate::routes::accounts::BALANCE_SQL;
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};
use std::collections::HashMap;

#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct SnapshotBreakdown {
    pub debts: f64,
    pub portfolios: Vec<PortfolioBreakdown>,
    pub accounts: Vec<AccountBreakdown>,
    pub base_currency: String,
}

#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct PortfolioBreakdown {
    pub portfolio_id: String,
    pub value: f64,
    pub currency: String,
}

#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct AccountBreakdown {
    pub account_id: String,
    pub value: f64,
    pub currency: String,
}

/// Write today's net-worth snapshot for one user.
/// Returns false when the day already has one — the caller decides what to
/// do then (the job skips, the inline path returns the existing row).
pub async fn write_snapshot(
    db: &crate::db::DbPool,
    user_id: &str,
    currency: &str,
    today: &str,
    now_iso: &str,
) -> AppResult<bool> {
    let existing: Option<(String,)> = query_as(
        "SELECT id FROM net_worth_snapshots WHERE user_id = ? AND snapshot_date = ?"
    )
    .bind(user_id)
    .bind(today)
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;
    if existing.is_some() { return Ok(false); }

    let debts = query_as::<_, (Option<f64>, Option<f64>, String)>(
        "SELECT amount, paid_amount, currency_code FROM debts WHERE user_id = ? AND status = 'active'"
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;
    let mut total_liabilities = 0.0;
    for (amount, paid_amount, currency_code) in debts {
        let remaining = amount.unwrap_or(0.0) - paid_amount.unwrap_or(0.0);
        total_liabilities += convert_amount(db, remaining, &currency_code, currency).await?;
    }

    let portfolios = query_as::<_, (String, String)>(
        "SELECT id, currency_code FROM portfolios WHERE user_id = ?"
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;
    let mut total_assets = 0.0;
    let mut portfolio_breakdown = Vec::new();
    for (portfolio_id, portfolio_currency) in portfolios {
        let holdings = query_as::<_, (Option<f64>, Option<f64>)>(
            "SELECT shares, current_price FROM investments WHERE portfolio_id = ?"
        )
        .bind(&portfolio_id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;
        let value = holdings.into_iter()
            .map(|(s, p)| s.unwrap_or(0.0) * p.unwrap_or(0.0))
            .sum::<f64>();
        total_assets += convert_amount(db, value, &portfolio_currency, currency).await?;
        portfolio_breakdown.push(PortfolioBreakdown {
            portfolio_id,
            value,
            currency: portfolio_currency,
        });
    }

    // Cash accounts — derived balance from accounts API
    let account_rows = query_as::<_, (String, String, Option<f64>)>(BALANCE_SQL)
        .bind(user_id)
        .bind(user_id)
        .bind(user_id)
        .fetch_all(db)
        .await
        .map_err(AppError::Database)?;
    let mut account_breakdown = Vec::new();
    for (account_id, account_currency, balance) in account_rows {
        let value = balance.unwrap_or(0.0);
        total_assets += convert_amount(db, value, &account_currency, currency).await?;
        account_breakdown.push(AccountBreakdown {
            account_id,
            value,
            currency: account_currency,
        });
    }

    let round4_fn = |n: f64| -> f64 { round4(n) };
    query(
        "INSERT INTO net_worth_snapshots (id, user_id, snapshot_date, currency_code, total_assets, total_liabilities, net_worth, breakdown, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
    )
    .bind(random_uuid())
    .bind(user_id)
    .bind(today)
    .bind(currency)
    .bind(round4_fn(total_assets))
    .bind(round4_fn(total_liabilities))
    .bind(round4_fn(total_assets - total_liabilities))
    .bind(serde_json::to_string(&SnapshotBreakdown {
        debts: total_liabilities,
        portfolios: portfolio_breakdown,
        accounts: account_breakdown,
        base_currency: currency.to_string(),
    }).unwrap())
    .bind(now_iso)
    .bind(now_iso)
    .execute(db)
    .await
    .map_err(AppError::Database)?;
    Ok(true)
}