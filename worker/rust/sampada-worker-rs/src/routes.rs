//! API route modules.

pub mod accounts;
pub mod ai_settings;
pub mod api_credentials;
pub mod feature_flags;
pub mod sectors;
pub mod auth;
pub mod backup;
pub mod budgets;
pub mod comms;
pub mod conversations;
pub mod dashboard;
pub mod data;
pub mod debts;
pub mod dispatch;
pub mod dividend_sips;
pub mod dpdp;
pub mod email;
pub mod exports;
pub mod goals;
pub mod health;
pub mod households;
pub mod insurance_policies;
pub mod investments;
pub mod maintenance;
pub mod networth;
pub mod onboarding;
pub mod payoff_plans;
pub mod portfolios;
pub mod probe;
pub mod push;
pub mod queue;
pub mod recurring_detection;
pub mod recurring_expenses;
pub mod statement_imports;
pub mod transactions;
pub mod trips;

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
        // Accounts
        .get_async("/api/v1/accounts", route!(accounts::accounts_index))
        .post_async("/api/v1/accounts", route!(accounts::accounts_create))
        .patch_async("/api/v1/accounts/:id", route!(accounts::accounts_update))
        .delete_async("/api/v1/accounts/:id", route!(accounts::accounts_delete))
        .post_async("/api/v1/accounts/:id/transfer", route!(accounts::accounts_transfer))
        // Budgets
        .get_async("/api/v1/budgets", route!(budgets::budgets_index))
        .get_async("/api/v1/budgets/overview", route!(budgets::budgets_overview))
        .get_async("/api/v1/budgets/:id", route!(budgets::budgets_show))
        .post_async("/api/v1/budgets", route!(budgets::budgets_create))
        .put_async("/api/v1/budgets/:id", route!(budgets::budgets_update))
        .patch_async("/api/v1/budgets/:id", route!(budgets::budgets_update))
        .delete_async("/api/v1/budgets/:id", route!(budgets::budgets_delete))
        // Recurring Expenses
        .get_async("/api/v1/recurring_expenses", route!(recurring_expenses::recurring_expenses_index))
        .get_async("/api/v1/recurring_expenses/calendar", route!(recurring_expenses::recurring_expenses_calendar))
        .get_async("/api/v1/recurring_expenses/:id", route!(recurring_expenses::recurring_expenses_show))
        .get_async("/api/v1/recurring_expenses/:id/calendar", route!(recurring_expenses::recurring_expenses_calendar_show))
        .post_async("/api/v1/recurring_expenses", route!(recurring_expenses::recurring_expenses_create))
        .put_async("/api/v1/recurring_expenses/:id", route!(recurring_expenses::recurring_expenses_update))
        .delete_async("/api/v1/recurring_expenses/:id", route!(recurring_expenses::recurring_expenses_delete))
        // Recurring Detection
        .get_async("/api/v1/recurring_detection", route!(recurring_detection::recurring_detection_index))
        .post_async("/api/v1/recurring_detection", route!(recurring_detection::recurring_detection_detect))
        .put_async("/api/v1/recurring_detection/:idx", route!(recurring_detection::recurring_detection_update_suggestion))
        // Statement Imports
        .post_async("/api/v1/statement_imports", route!(statement_imports::statement_imports_create))
        .get_async("/api/v1/statement_imports/:id", route!(statement_imports::statement_imports_show))
        .post_async("/api/v1/statement_imports/:id/confirm", route!(statement_imports::statement_imports_confirm))
        // Debts
        .get_async("/api/v1/debts", route!(debts::debts_index))
        .get_async("/api/v1/debts/:id", route!(debts::debts_show))
        .post_async("/api/v1/debts", route!(debts::debts_create))
        .put_async("/api/v1/debts/:id", route!(debts::debts_update))
        .patch_async("/api/v1/debts/:id", route!(debts::debts_update))
        .delete_async("/api/v1/debts/:id", route!(debts::debts_delete))
        .post_async("/api/v1/debts/:id/simulate", route!(debts::debts_simulate))
        // Payoff Plans
        .get_async("/api/v1/payoff_plans", route!(payoff_plans::payoff_plans_index))
        .get_async("/api/v1/payoff_plans/:id", route!(payoff_plans::payoff_plans_show))
        .post_async("/api/v1/payoff_plans", route!(payoff_plans::payoff_plans_create))
        .put_async("/api/v1/payoff_plans/:id", route!(payoff_plans::payoff_plans_update))
        .patch_async("/api/v1/payoff_plans/:id", route!(payoff_plans::payoff_plans_update))
        .delete_async("/api/v1/payoff_plans/:id", route!(payoff_plans::payoff_plans_delete))
        // Goals
        .get_async("/api/v1/goals", route!(goals::goals_index))
        .get_async("/api/v1/goals/:id", route!(goals::goals_show))
        .post_async("/api/v1/goals", route!(goals::goals_create))
        .put_async("/api/v1/goals/:id", route!(goals::goals_update))
        .patch_async("/api/v1/goals/:id", route!(goals::goals_update))
        .delete_async("/api/v1/goals/:id", route!(goals::goals_delete))
        .get_async("/api/v1/goals/:id/monte_carlo", route!(goals::goals_monte_carlo))
        .get_async("/api/v1/goals/:id/risk_comparison", route!(goals::goals_risk_comparison))
        // Insurance Policies
        .get_async("/api/v1/insurance_policies", route!(insurance_policies::insurance_policies_index))
        .get_async("/api/v1/insurance_policies/:id", route!(insurance_policies::insurance_policies_show))
        .post_async("/api/v1/insurance_policies", route!(insurance_policies::insurance_policies_create))
        .put_async("/api/v1/insurance_policies/:id", route!(insurance_policies::insurance_policies_update))
        .patch_async("/api/v1/insurance_policies/:id", route!(insurance_policies::insurance_policies_update))
        .delete_async("/api/v1/insurance_policies/:id", route!(insurance_policies::insurance_policies_delete))
        // Onboarding
        .get_async("/api/v1/onboarding/snapshot", route!(onboarding::onboarding_snapshot))
        .post_async("/api/v1/onboarding/complete", route!(onboarding::onboarding_complete))
        // Portfolios
        .get_async("/api/v1/portfolios", route!(portfolios::portfolios_index))
        .get_async("/api/v1/portfolios/:id", route!(portfolios::portfolios_show))
        .post_async("/api/v1/portfolios", route!(portfolios::portfolios_create))
        .put_async("/api/v1/portfolios/:id", route!(portfolios::portfolios_update))
        .patch_async("/api/v1/portfolios/:id", route!(portfolios::portfolios_update))
        .delete_async("/api/v1/portfolios/:id", route!(portfolios::portfolios_delete))
        .post_async("/api/v1/portfolios/:id/rebalance", route!(portfolios::portfolios_rebalance))
        .post_async("/api/v1/portfolios/:id/rebalance_v2", route!(portfolios::portfolios_rebalance_v2))
        .get_async("/api/v1/portfolios/:id/rebalance_config", route!(portfolios::portfolios_rebalance_config))
        .put_async("/api/v1/portfolios/:id/rebalance_config", route!(portfolios::portfolios_rebalance_config_update))
        // Investments
        .get_async("/api/v1/investments", route!(investments::investments_index))
        .post_async("/api/v1/investments", route!(investments::investments_create))
        .put_async("/api/v1/investments/:id", route!(investments::investments_update))
        .delete_async("/api/v1/investments/:id", route!(investments::investments_delete))
        // Dividend SIPs
        .get_async("/api/v1/dividend_sips", route!(dividend_sips::dividend_sips_index))
        .get_async("/api/v1/dividend_sips/:id", route!(dividend_sips::dividend_sips_show))
        .post_async("/api/v1/dividend_sips", route!(dividend_sips::dividend_sips_create))
        .put_async("/api/v1/dividend_sips/:id", route!(dividend_sips::dividend_sips_update))
        .delete_async("/api/v1/dividend_sips/:id", route!(dividend_sips::dividend_sips_delete))
        .get_async("/api/v1/dividend_sips/:id/suggest", route!(dividend_sips::dividend_sips_suggest))
        // Households
        .get_async("/api/v1/households/pending_invites", route!(households::households_pending_invites))
        .get_async("/api/v1/households", route!(households::households_index))
        .post_async("/api/v1/households", route!(households::households_create))
        .get_async("/api/v1/households/:id", route!(households::households_show))
        .get_async("/api/v1/households/:id/dashboard", route!(households::households_dashboard))
        .get_async("/api/v1/households/:id/members", route!(households::households_members))
        .put_async("/api/v1/households/:id", route!(households::households_update))
        .patch_async("/api/v1/households/:id", route!(households::households_update))
        .delete_async("/api/v1/households/:id", route!(households::households_delete))
        .post_async("/api/v1/households/:id/invite", route!(households::households_invite))
        .post_async("/api/v1/households/:id/accept_invite", route!(households::households_accept_invite))
        .post_async("/api/v1/households/:id/decline_invite", route!(households::households_decline_invite))
        .delete_async("/api/v1/households/:id/leave", route!(households::households_leave))
        // Trips
        .get_async("/api/v1/trips", route!(trips::trips_index))
        .post_async("/api/v1/trips", route!(trips::trips_create))
        .get_async("/api/v1/trips/:id", route!(trips::trips_show))
        .put_async("/api/v1/trips/:id", route!(trips::trips_update))
        .patch_async("/api/v1/trips/:id", route!(trips::trips_update))
        .delete_async("/api/v1/trips/:id", route!(trips::trips_delete))
        .get_async("/api/v1/trips/:tripId/trip_members", route!(trips::trip_members_index))
        .post_async("/api/v1/trips/:tripId/trip_members", route!(trips::trip_members_create))
        .delete_async("/api/v1/trips/:tripId/trip_members/:id", route!(trips::trip_members_delete))
        .get_async("/api/v1/trips/:tripId/trip_expenses", route!(trips::trip_expenses_index))
        .post_async("/api/v1/trips/:tripId/trip_expenses", route!(trips::trip_expenses_create))
        .delete_async("/api/v1/trips/:tripId/trip_expenses/:id", route!(trips::trip_expenses_delete))
        .get_async("/api/v1/trips/:tripId/trip_settlements", route!(trips::trip_settlements_index))
        .post_async("/api/v1/trips/:tripId/trip_settlements", route!(trips::trip_settlements_create))
        // DPDP
        .get_async("/api/v1/dpdp/consent", route!(dpdp::dpdp_consent_get))
        .post_async("/api/v1/dpdp/consent", route!(dpdp::dpdp_consent_post))
        .post_async("/api/v1/dpdp/erasure", route!(dpdp::dpdp_erasure_post))
        .get_async("/api/v1/dpdp/deletion-requests", route!(dpdp::dpdp_deletion_requests_get))
        .post_async("/api/v1/dpdp/cancel-deletion", route!(dpdp::dpdp_cancel_deletion_post))
        .post_async("/api/v1/dpdp/full-export", route!(dpdp::dpdp_full_export_post))
        .post_async("/api/v1/dpdp/grievance", route!(dpdp::dpdp_grievance_post))
        // Exports
        .get_async("/api/v1/exports", route!(exports::exports_formats))
        .get_async("/api/v1/exports/:type", route!(exports::exports_download))
        // AI Settings
        .get_async("/api/v1/ai_settings", route!(ai_settings::ai_settings_show))
        .put_async("/api/v1/ai_settings", route!(ai_settings::ai_settings_update))
        .delete_async("/api/v1/ai_settings", route!(ai_settings::ai_settings_destroy))
        // Feature Flags
        .get_async("/api/v1/feature_flags", route!(feature_flags::feature_flags_show))
        // Sectors
        .get_async("/api/v1/sectors", route!(sectors::sectors_index))
        // Conversations
        .get_async("/api/v1/conversations", route!(conversations::conversations_index))
        .post_async("/api/v1/conversations", route!(conversations::conversations_create))
        .get_async("/api/v1/conversations/:id", route!(conversations::conversations_show))
        .delete_async("/api/v1/conversations/:id", route!(conversations::conversations_destroy))
        .get_async("/api/v1/conversations/:id/messages", route!(conversations::messages_index))
        .post_async("/api/v1/conversations/:id/messages", route!(conversations::messages_create))
        // API Credentials
        .get_async("/api/v1/api_credentials", route!(api_credentials::api_credentials_index))
        .post_async("/api/v1/api_credentials", route!(api_credentials::api_credentials_create))
        .put_async("/api/v1/api_credentials/:id", route!(api_credentials::api_credentials_update))
        .delete_async("/api/v1/api_credentials/:id", route!(api_credentials::api_credentials_destroy))
        // Push Subscriptions
        .get_async("/api/v1/push_subscriptions", route!(push::push_subscriptions_index))
        .post_async("/api/v1/push_subscriptions", route!(push::push_subscriptions_create))
        .delete_async("/api/v1/push_subscriptions/:id", route!(push::push_subscriptions_destroy))
        .get_async("/api/v1/push_subscriptions/vapid_public_key", route!(push::push_vapid_public_key))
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
