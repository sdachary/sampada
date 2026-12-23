//! Job dispatch: 9 Rails Sidekiq cron schedules consolidated into 2 wrangler
//! cron triggers (free plan caps cron triggers per worker).
//! Ported from jobs/dispatch.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::routes::data::{exchange_rate_sync_handler, import_market_data_handler, price_refresh_handler};
use crate::routes::backup::{security_health_check_handler, database_backup_handler};
use crate::routes::comms::expense_reminder_check;
use crate::routes::maintenance::{
    check_deletions_handler, cleanup_statement_imports_handler, net_worth_snapshot_handler,
    purge_dead_letters_handler, purge_expired_sessions_handler, sync_cleaner_handler,
};
use chrono::{Datelike, Timelike};

/// Which jobs fire for a given cron event at `now` (UTC).
/// - every 30 min: check_deletions
/// - at minute 0 of every hour: sync_cleaner, cleanup_statement_imports,
///   purge_expired_sessions, purge_dead_letters, price_refresh;
///   exchange_rate_sync when hour % 6 == 0;
///   import_market_data at 21:00 UTC Mon–Fri (after market close).
/// - 02/03/04/09 UTC daily: security_health_check, database_backup,
///   net_worth_snapshot, expense_reminder_check.
pub fn jobs_for_cron(cron: &str, now: &chrono::DateTime<chrono::Utc>) -> Vec<&'static str> {
    let minute = now.minute();
    let hour = now.hour();
    let day = now.weekday().number_from_sunday(); // 0 Sun .. 6 Sat

    if cron == "*/30 * * * *" {
        let mut jobs = vec!["check_deletions"];
        if minute == 0 {
            jobs.extend_from_slice(&[
                "sync_cleaner", "cleanup_statement_imports", "purge_expired_sessions", 
                "purge_dead_letters", "price_refresh"
            ]);
            if hour % 6 == 0 { jobs.push("exchange_rate_sync"); }
            if hour == 21 && day >= 1 && day <= 5 { jobs.push("import_market_data"); }
        }
        return jobs;
    }

    if cron == "0 2,3,4,9 * * *" {
        let by_hour = std::collections::HashMap::from([
            (2, "security_health_check"),
            (3, "database_backup"),
            (4, "net_worth_snapshot"),
            (9, "expense_reminder_check"),
        ]);
        if let Some(job) = by_hour.get(&hour) {
            return vec![*job];
        }
        return vec![];
    }

    vec![]
}

// Workers run single-threaded WASM: JS-backed futures are !Send, so use a
// local boxed future rather than the Send-requiring BoxFuture.
type JobHandler = for<'a> fn(&'a worker::Env, std::time::SystemTime) -> futures::future::LocalBoxFuture<'a, AppResult<()>>;

lazy_static::lazy_static! {
    static ref HANDLERS: std::collections::HashMap<&'static str, JobHandler> = {
        let mut m: std::collections::HashMap<&'static str, JobHandler> = std::collections::HashMap::new();
        m.insert("check_deletions", |env, now| Box::pin(check_deletions_handler(env, now)));
        m.insert("sync_cleaner", |env, now| Box::pin(sync_cleaner_handler(env, now)));
        m.insert("cleanup_statement_imports", |env, now| Box::pin(cleanup_statement_imports_handler(env, now)));
        m.insert("purge_expired_sessions", |env, now| Box::pin(purge_expired_sessions_handler(env, now)));
        m.insert("purge_dead_letters", |env, now| Box::pin(purge_dead_letters_handler(env, now)));
        m.insert("price_refresh", |env, now| Box::pin(price_refresh_handler(env, now)));
        m.insert("exchange_rate_sync", |env, now| Box::pin(crate::routes::data::exchange_rate_sync_handler(env, now)));
        m.insert("import_market_data", |env, now| Box::pin(crate::routes::data::import_market_data_handler(env, now)));
        m.insert("net_worth_snapshot", |env, now| Box::pin(net_worth_snapshot_handler(env, now)));
        m.insert("security_health_check", |env, now| Box::pin(security_health_check_handler(env, now)));
        m.insert("database_backup", |env, now| Box::pin(database_backup_handler(env, now)));
        m.insert("expense_reminder_check", |env, now| Box::pin(crate::routes::comms::expense_reminder_check_handler(env, now)));
        m
    };
}

/// Run one job, never throwing: cron handlers must not take down the sweep.
pub async fn run_job(name: &str, env: &worker::Env, now: std::time::SystemTime) -> AppResult<&'static str> {
    let t0 = crate::util::now_ms();
    match HANDLERS.get(name) {
        Some(handler) => {
            match handler(env, now).await {
                Ok(()) => {
                    println!("{}", serde_json::json!({ "job": name, "status": "ok", "ms": crate::util::now_ms().saturating_sub(t0) }));
                    Ok("ok")
                }
                Err(e) => {
                    println!("{}", serde_json::json!({ "job": name, "status": "error", "error": e.to_string(), "ms": crate::util::now_ms().saturating_sub(t0) }));
                    Ok("error")
                }
            }
        }
        None => {
            println!("{}", serde_json::json!({ "job": name, "status": "error", "error": "unknown job" }));
            Ok("error")
        }
    }
}

/// scheduled() entry point: dispatch every job this cron event is due for.
pub async fn handle_scheduled(cron: &str, env: &worker::Env) -> AppResult<Vec<String>> {
    let now = chrono::Utc::now();
    let jobs = jobs_for_cron(cron, &now);
    for job in &jobs {
        run_job(job, env, crate::util::system_now()).await?;
    }
    Ok(jobs.iter().map(|s| s.to_string()).collect())
}