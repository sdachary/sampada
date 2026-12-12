//! Sampada Cloudflare Worker — native worker::Router
//!
//! This crate replaces the Hono/TypeScript worker with a native Rust
//! implementation using Cloudflare's native `worker::Router`.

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
