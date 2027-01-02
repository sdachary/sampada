//! Sampada Cloudflare Worker — native worker::Router
//!
//! This crate replaces the Hono/TypeScript worker with a native Rust
//! implementation using Cloudflare's native `worker::Router`.

pub mod bulk_entry;
pub mod config;
pub mod crypto;
pub mod db;
pub mod email;
pub mod embed_client;
pub mod error;
pub mod extractors;
pub mod http;
pub mod jobs;
pub mod middleware;
pub mod rate_limit;
pub mod routes;
pub mod state;
pub mod util;
pub mod vectors;
pub mod webauthn;

pub use state::AppState;
pub use config::Config;
pub use routes::create_router;

use worker::*;

/// Cloudflare Worker entry point. Must live in the cdylib (lib.rs) to be exported.
#[event(fetch)]
pub async fn fetch(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    let config = Config::from_worker_env(&env);
    let d1 = env.d1("DB")?;
    let db = db::create_pool(d1).await.map_err(|e| Error::RustError(format!("DB error: {:?}", e)))?;
    let state = AppState::new(config, db).map_err(|e| Error::RustError(format!("State error: {:?}", e)))?;
    create_router(state).run(req, env).await
}

/// Cron entry point: dispatch the jobs due for this trigger, then drain the
/// queue. Mirrors the TypeScript worker's `scheduled` handler.
#[event(scheduled)]
pub async fn scheduled(event: ScheduledEvent, env: Env, ctx: ScheduleContext) {
    let cron = event.cron();
    ctx.wait_until(async move {
        let run = async {
            let d1 = env.d1("DB").map_err(|e| e.to_string())?;
            let db = db::create_pool(d1).await.map_err(|e| e.to_string())?;
            routes::dispatch::handle_scheduled(&cron, &env).await.map_err(|e| e.to_string())?;
            routes::queue::drain_due(&db, &env, chrono::Utc::now(), 50)
                .await
                .map_err(|e| e.to_string())
        }
        .await;
        if let Err(e) = run {
            println!("{}", serde_json::json!({ "job": "scheduled", "error": e }));
        }
    });
}
