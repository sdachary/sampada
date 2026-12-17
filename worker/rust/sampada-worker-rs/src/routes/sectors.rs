// Sectors route — GET /api/v1/sectors
// Returns list of sectors from the database.

use crate::middleware::with_cors;
use crate::middleware::check_origin;
use crate::extractors::{get_auth_user, get_origin_header};
use crate::state::AppState;
use crate::error::{AppError, AppResult};
use worker::{Request, Response, Result, RouteContext};
use sqlx::FromRow;

#[derive(FromRow)]
struct SectorRow {
    id: String,
    name: String,
    color: String,
}

pub async fn sectors_index(
    req: worker::Request,
    ctx: worker::RouteContext<crate::state::AppState>,
) -> crate::error::AppResult<worker::Response> {
    let origin = crate::routes::get_origin_header(&req).0;
    if let Err(e) = crate::middleware::check_origin(&req, &ctx.data) {
        return Err(crate::error::AppError::Forbidden(e.to_string()));
    }

    // Require authentication
    let _user = crate::extractors::get_auth_user(&req, &ctx.data).await
        .map_err(|e| worker::Error::RustError(e.to_string()))?;

    let db = &ctx.data.db;
    let rows: Vec<SectorRow> = sqlx::query_as::<_, SectorRow>("SELECT id, name, color FROM sectors ORDER BY name ASC")
        .fetch_all(db)
        .await
        .map_err(|e| worker::Error::RustError(e.to_string()))?;

    let sectors: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|row| serde_json::json!({
            "id": row.id,
            "name": row.name,
            "color": row.color,
        }))
        .collect();

    let response = worker::Response::from_json(&serde_json::json!(sectors))?;
    Ok(crate::middleware::with_cors(response, None))
}
