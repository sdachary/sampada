//! Probe routes — synthetic authenticated D1 probe for Gatus.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::crypto::sha256_hex;
use chrono::Utc;

#[derive(serde::Serialize)]
pub struct ProbeResponse {
    pub ok: bool,
    pub query_ms: u64,
}

pub async fn probe_d1(
    req: Request,
    ctx: RouteContext<AppState>,
) -> AppResult<Response> {
    let token = req
        .headers()
        .get("Authorization")?
        .and_then(|h| h.strip_prefix("Bearer ").map(|s| s.trim().to_string()));

    let secret = ctx.data.config.d1_probe_token.as_deref();
    if secret.is_none() || token.is_none() {
        return Err(AppError::Unauthorized("missing probe token".into()));
    }

    let token = token.unwrap();
    let token_hash = sha256_hex(&token);
    let secret_hash = sha256_hex(secret.unwrap());
    if token_hash != secret_hash {
        return Err(AppError::Unauthorized("invalid probe token".into()));
    }

    let start = crate::util::now_ms();
    let db = &ctx.data.db;
    let user_id = "00000000-0000-0000-0000-000000000000";

    // Same seven dashboard aggregations + snapshot read, against an id that has
    // no rows. Read-only by construction; this is not a real user account.
    let debt_fut = sqlx::query(
        "SELECT COALESCE(SUM(amount - paid_amount), 0) AS total FROM debts WHERE user_id = ? AND status = 'active'"
    )
    .bind(user_id)
    .fetch_optional(db);

    let investment_fut = sqlx::query(
        "SELECT COALESCE(SUM(COALESCE(i.shares, 0) * COALESCE(i.current_price, 0)), 0) AS total
         FROM investments i JOIN portfolios p ON p.id = i.portfolio_id WHERE p.user_id = ?"
    )
    .bind(user_id)
    .fetch_optional(db);

    let recurring_fut = sqlx::query(
        "SELECT COALESCE(SUM(amount), 0) AS total FROM recurring_expenses WHERE user_id = ? AND active = 1"
    )
    .bind(user_id)
    .fetch_optional(db);

    let portfolio_count_fut = sqlx::query(
        "SELECT COUNT(*) AS n FROM portfolios WHERE user_id = ?"
    )
    .bind(user_id)
    .fetch_optional(db);

    let unread_fut = sqlx::query(
        "SELECT COUNT(*) AS n FROM notifications WHERE user_id = ? AND read = 0"
    )
    .bind(user_id)
    .fetch_optional(db);

    let journey_fut = sqlx::query(
        "SELECT zero_day_target FROM journeys WHERE user_id = ? ORDER BY created_at ASC LIMIT 1"
    )
    .bind(user_id)
    .fetch_optional(db);

    let snapshots_fut = sqlx::query(
        "SELECT snapshot_date, net_worth FROM net_worth_snapshots WHERE user_id = ? ORDER BY snapshot_date DESC LIMIT 12"
    )
    .bind(user_id)
    .fetch_all(db);

    // Sequential awaits (tokio not available in worker environment)
    let debt_row = debt_fut.await?;
    let investment_row = investment_fut.await?;
    let recurring_row = recurring_fut.await?;
    let portfolio_row = portfolio_count_fut.await?;
    let unread_row = unread_fut.await?;
    let journey_row = journey_fut.await?;
    let snapshots = snapshots_fut.await?;

    // Consume results to avoid unused variable warnings
    let _ = debt_row;
    let _ = investment_row;
    let _ = recurring_row;
    let _ = portfolio_row;
    let _ = unread_row;
    let _ = journey_row;
    let _ = snapshots;

    let query_ms = crate::util::now_ms().saturating_sub(start);

    Ok(Response::from_json(&ProbeResponse { ok: true, query_ms })?)
}