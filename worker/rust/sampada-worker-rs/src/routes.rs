//! API route modules.

pub mod auth;
pub mod dashboard;
pub mod health;
pub mod probe;
pub mod transactions;

use worker::{Request, Response, Result, RouteContext, Router};
use crate::state::AppState;
use crate::error::AppError;
use crate::extractors::get_origin_header;
use crate::middleware::{check_origin, with_cors};

/// Adapt an application handler to worker::Router's handler signature.
macro_rules! route {
    ($f:path) => {
        |req: Request, ctx: RouteContext<AppState>| async move {
            let origin = get_origin_header(&req).0;
            if let Err(e) = check_origin(&req, &ctx.data) {
                return Ok(with_cors(e.into_response(), origin.as_deref()));
            }
            let result: crate::error::AppResult<Response> = $f(req, ctx).await;
            Ok(with_cors(result.unwrap_or_else(|e: AppError| e.into_response()), origin.as_deref()))
        }
    };
}

/// Create the main application router.
pub fn create_router(state: AppState) -> Router<'static, AppState> {
    Router::with_data(state)
        .get_async("/up", |_: Request, _: RouteContext<AppState>| async move {
            Ok(health::health_check().await)
        })
        // Probe (A8 — synthetic D1 probe for Gatus)
        .get_async("/api/v1/probe/d1", route!(probe::probe_d1))
        // Dashboard (requires auth)
        .get_async("/api/v1/dashboard", route!(dashboard::dashboard_get))
        .get_async("/api/v1/dashboard/projection", route!(dashboard::dashboard_projection))
        // Transactions
        .get_async("/api/v1/transactions", route!(transactions::transactions_index))
        .get_async("/api/v1/transactions/:id", route!(transactions::transactions_show))
        .post_async("/api/v1/transactions", route!(transactions::transactions_create))
        .put_async("/api/v1/transactions/:id", route!(transactions::transactions_update))
        .patch_async("/api/v1/transactions/:id", route!(transactions::transactions_update))
        .delete_async("/api/v1/transactions/:id", route!(transactions::transactions_delete))
        .post_async("/api/v1/transactions/bulk_create", route!(transactions::transactions_bulk_create))
        .get_async("/api/v1/transactions/monthly_totals", route!(transactions::transactions_monthly_totals))
        // Auth
        .post_async("/api/v1/auth/register/begin", route!(auth::register_begin))
        .post_async("/api/v1/auth/register/finish", route!(auth::register_finish))
        .post_async("/api/v1/auth/login/begin", route!(auth::login_begin))
        .post_async("/api/v1/auth/login/finish", route!(auth::login_finish))
        .post_async("/api/v1/auth/magic-link/request", route!(auth::magic_link_request))
        .post_async("/api/v1/auth/magic-link/verify", route!(auth::magic_link_verify))
        .post_async("/api/v1/auth/otp/request", route!(auth::otp_request))
        .post_async("/api/v1/auth/otp/verify", route!(auth::otp_verify))
        .get_async("/api/v1/auth/verify", route!(auth::session_verify))
        .get_async("/api/v1/auth/me", route!(auth::get_me))
        .patch_async("/api/v1/auth/profile", route!(auth::update_profile))
        .post_async("/api/v1/auth/logout", route!(auth::logout))
        .get_async("/api/v1/auth/passkeys", route!(auth::list_passkeys))
        .delete_async("/api/v1/auth/passkeys/:id", route!(auth::delete_passkey))
        .get_async("/api/v1/auth/passkeys/register/options", route!(auth::passkey_register_options))
        .post_async("/api/v1/auth/passkeys/register", route!(auth::passkey_register))
        .get_async("/api/v1/auth/passkeys/auth/options", route!(auth::passkey_auth_options))
        .post_async("/api/v1/auth/passkeys/auth/verify", route!(auth::passkey_auth_verify))
}
