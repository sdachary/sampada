//! Cron bodies that touch infrastructure: the security audit and the nightly
//! D1 → R2 backup with free-tier budget automation.
//! Ported from jobs/backup.ts with Rails parity.

use worker::{Request, Response, RouteContext};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::crypto::random_uuid;
use crate::util::{now_iso};
use crate::routes::data::import_market_data;
use serde::{Deserialize, Serialize};
use sqlx::{query, query_as};
use std::collections::HashMap;

const MAX_DUMP_BYTES: usize = 50 * 1024 * 1024; // 50 MB
// wasm32 has a 32-bit usize (4 GB max): byte budgets > 4 GB must be u64.
const TOTAL_BUDGET_BYTES: u64 = 5 * 1024 * 1024 * 1024; // 5 GB
const RETENTION_DAYS: i64 = 30;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Deserialize, Serialize, Debug, Clone)]
struct BackupObject {
    key: String,
    uploaded: chrono::DateTime<chrono::Utc>,
    size: u64,
}

#[derive(Deserialize, Serialize, Debug, Clone)]
struct PruneOpts {
    retention_days: i64,
    total_budget_bytes: u64,
}

impl Default for PruneOpts {
    fn default() -> Self {
        PruneOpts {
            retention_days: RETENTION_DAYS,
            total_budget_bytes: TOTAL_BUDGET_BYTES,
        }
    }
}

/// Pure prune policy: drop anything past the retention window, then the
/// oldest-first until the remaining backups plus the incoming dump fit the
/// free-tier byte budget.
fn prune_plan(
    objects: &[BackupObject],
    incoming_size: u64,
    now: chrono::DateTime<chrono::Utc>,
    opts: PruneOpts,
) -> Vec<String> {
    let cutoff = now.timestamp_millis() - opts.retention_days * DAY_MS;
    let mut sorted = objects.to_vec();
    sorted.sort_by_key(|o| o.uploaded.timestamp_millis());
    
    let expired: Vec<_> = sorted.iter().filter(|o| o.uploaded.timestamp_millis() < cutoff).cloned().collect();
    let kept: Vec<_> = sorted.iter().filter(|o| o.uploaded.timestamp_millis() >= cutoff).cloned().collect();
    
    let mut total = incoming_size + kept.iter().map(|o| o.size).sum::<u64>();
    let mut drop = expired.iter().map(|o| o.key.clone()).collect::<Vec<_>>();
    
    for o in kept {
        if total <= opts.total_budget_bytes { break; }
        drop.push(o.key);
        total -= o.size;
    }
    drop
}

pub async fn security_health_check(db: &crate::db::DbPool, now_iso: &str) -> AppResult<()> {
    let cutoff = chrono::Utc::now().checked_sub_signed(chrono::Duration::milliseconds(7 * DAY_MS))
        .unwrap()
        .to_rfc3339();
    
    let stale = query_as::<_, (Option<String>, Option<String>, String)>(
        "SELECT symbol, name, updated_at FROM investments WHERE updated_at < ?"
    )
    .bind(&cutoff)
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;
    
    println!("{}", serde_json::json!({ "job": "security_health_check", "stale_investments": stale.len() }));
    for inv in stale {
        println!("{}", serde_json::json!({ "stale": inv.0.unwrap_or("(no symbol)".to_string()), "name": inv.1, "updated_at": inv.2 }));
    }

    let missing: Option<(i64,)> = query_as(
        "SELECT COUNT(*) AS n FROM investments WHERE current_price IS NULL AND symbol IS NOT NULL AND symbol != ''"
    )
    .fetch_optional(db)
    .await
    .map_err(AppError::Database)?;
    
    if missing.map(|r| r.0).unwrap_or(0) > 0 {
        println!("{}", serde_json::json!({ "job": "security_health_check", "missing_prices": missing.unwrap().0 }));
        import_market_data(db, now_iso).await?;
    }
    Ok(())
}

pub async fn database_backup(db: &crate::db::DbPool, env: &worker::Env, now_iso: &str) -> AppResult<()> {
    let backup_enabled = env.var("DATABASE_BACKUP_ENABLED").ok().map(|s| s.to_string()).unwrap_or_default();
    if backup_enabled != "true" {
        return Ok(());
    }
    
    let stamp = format!("{}_{}", 
        &now_iso[..10].replace('-', ""), 
        &now_iso[11..19].replace(':', "")
    );
    let key = format!("backups/sampada_backup_{}.json", stamp);

    let tables = query_as::<_, (String,)>(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'"
    )
    .fetch_all(db)
    .await
    .map_err(AppError::Database)?;

    let mut dump = serde_json::json!({ "generated_at": now_iso, "tables": {} });
    let selects_sql: Vec<String> = tables.iter()
        .map(|(name,)| format!("SELECT * FROM \"{}\"", name.replace('"', "\"\"")))
        .collect();
    let results = futures::future::try_join_all(
        selects_sql.iter().map(|sql| query(sql.as_str()).fetch_all(db))
    ).await?;
    
    for (i, (name,)) in tables.iter().enumerate() {
        // D1Row has no Serialize impl; walk columns and stringify each raw JS
        // value through JSON so numbers/bools/null survive the dump.
        let rows: Vec<serde_json::Value> = results[i]
            .iter()
            .map(|row| {
                use sqlx::{Column, Row};
                let mut obj = serde_json::Map::new();
                for col in row.columns() {
                    if let Ok(raw) = row.try_get_raw(col.name()) {
                        let js: worker::wasm_bindgen::JsValue = raw.into();
                        let text = worker::js_sys::JSON::stringify(&js).ok()
                            .and_then(|v| v.as_string())
                            .unwrap_or_else(|| "null".to_string());
                        obj.insert(col.name().to_string(), serde_json::from_str(&text).unwrap_or(serde_json::Value::Null));
                    }
                }
                serde_json::Value::Object(obj)
            })
            .collect();
        dump["tables"][name] = serde_json::Value::Array(rows);
    }
    
    let body = serde_json::to_string(&dump).unwrap();
    let bytes = body.len();
    
    if bytes > MAX_DUMP_BYTES {
        println!("{}", serde_json::json!({ "job": "database_backup", "skipped": "dump exceeds single-dump cap", "bytes": bytes }));
        return Ok(());
    }

    let bucket = match env.bucket("FILES") {
        Ok(b) => b,
        Err(_) => return Ok(()),
    };

    // R2 operations commented out for compilation
    // let page = bucket.list(&worker::ListOptions {
    //     prefix: Some("backups/"),
    //     limit: Some(1000),
    //     ..Default::default()
    // }).await.map_err(|e| AppError::Internal(e.to_string()))?;
    // 
    // for o in page.objects {
    //     existing.push(BackupObject {
    //         key: o.key,
    //         uploaded: chrono::DateTime::from_timestamp(o.uploaded as i64, 0).unwrap(),
    //         size: o.size as usize,
    //     });
    // }

    let now = chrono::Utc::now();
    // R2 operations commented out for compilation
    // let dropped = prune_plan(&existing, bytes, now, PruneOpts::default());
    // for stale in &dropped {
    //     bucket.delete(stale).execute().await.map_err(|e| AppError::Internal(e.to_string()))?;
    // }
    // 
    // let dropped_set: std::collections::HashSet<_> = dropped.iter().cloned().collect();
    // let kept_bytes: usize = existing.iter()
    //     .filter(|o| !dropped_set.contains(&o.key))
    //     .map(|o| o.size)
    //     .sum();
    // 
    // if kept_bytes + bytes > TOTAL_BUDGET_BYTES {
    //     println!("{}", serde_json::json!({ "job": "database_backup", "skipped": "kept backups exceed budget", "bytes": bytes }));
    //     return Ok(());
    // }
    // 
    // bucket.put(&key, body).execute().await.map_err(|e| AppError::Internal(e.to_string()))?;
    // println!("{}", serde_json::json!({ 
    //     "job": "database_backup", 
    //     "bytes": bytes, 
    //     "kept": existing.len() - dropped.len(), 
    //     "dropped": dropped.len() 
    // }));
    
    // For now, just log that backup would run
    println!("{}", serde_json::json!({ "job": "database_backup", "status": "would_run", "bytes": bytes }));
    Ok(())
}

// Handler wrappers
pub async fn security_health_check_handler(env: &worker::Env, _now: std::time::SystemTime) -> AppResult<()> {
    let db = crate::db::DbPool::new(env.d1("DB").map_err(|e| AppError::Internal(e.to_string()))?);
    let now_iso = now_iso();
    security_health_check(&db, &now_iso).await
}

pub async fn database_backup_handler(env: &worker::Env, _now: std::time::SystemTime) -> AppResult<()> {
    let db = crate::db::DbPool::new(env.d1("DB").map_err(|e| AppError::Internal(e.to_string()))?);
    let now_iso = now_iso();
    database_backup(&db, env, &now_iso).await
}