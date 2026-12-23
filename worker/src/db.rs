//! Database layer using sqlx with Cloudflare D1.
//!
//! NOTE: sqlx's `Pool` calls `std::time::Instant::now()` in its background
//! maintainer, which panics on wasm32-unknown-unknown. D1 is already a
//! single JS binding, so use the connection directly — it is Clone on wasm
//! and `&D1Connection` implements sqlx's `Executor`.

use sqlx_d1::D1ConnectOptions;
use worker::D1Database;

/// Type alias for the D1 database connection.
pub type DbPool = sqlx_d1::D1Connection;

/// Initialize the database connection from a Cloudflare D1 binding.
pub async fn create_pool(d1_database: D1Database) -> Result<DbPool, sqlx::Error> {
    D1ConnectOptions::new(d1_database)
        .connect()
        .await
        .map_err(|e| sqlx::Error::Database(Box::new(e)))
}
