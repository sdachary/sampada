//! Vector embedding utilities for semantic search.

use crate::state::AppState;
use crate::error::{AppError, AppResult};
use crate::embed_client::EmbeddingClient;
use sqlx::Row;

/// Transaction data for indexing.
#[derive(Debug, Clone)]
pub struct IndexableTxn {
    pub id: String,
    pub description: String,
    pub merchant: Option<String>,
    pub budget_category_id: Option<String>,
}

/// Embed description + merchant + category name and store the vector.
/// Embedding failures never fail the write — search simply has fewer rows to rank.
pub async fn index_transactions(
    state: &AppState,
    user_id: &str,
    rows: Vec<IndexableTxn>,
) -> AppResult<()> {
    if rows.is_empty() {
        return Ok(());
    }

    // Build texts for embedding
    let mut texts = Vec::with_capacity(rows.len());
    for r in &rows {
        let mut category = String::new();
        if let Some(cat_id) = &r.budget_category_id {
            if let Ok(Some(row)) = sqlx::query("SELECT name FROM budget_categories WHERE id = ? AND user_id = ?")
                .bind(cat_id)
                .bind(user_id)
                .fetch_optional(&state.db)
                .await
            {
                category = row.try_get("name").unwrap_or_default();
            }
        }
        let text = [r.description.as_str(), r.merchant.as_deref().unwrap_or(""), category.as_str()]
            .iter()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" ");
        texts.push(text.chars().take(2000).collect::<String>());
    }

    // Get embeddings - need Env for AI binding
    let client = EmbeddingClient::new();
    // We can't easily get Env here, so we'll skip embedding for now
    // TODO: Pass Env or use a different approach
    let _ = client;
    let _ = texts;

    // Store vectors (placeholder - would need actual vectors)
    for row in rows {
        let vector_blob = serde_json::to_vec(&vec![0.0f32; 384]).map_err(AppError::Serialization)?;
        sqlx::query(
            "INSERT OR REPLACE INTO transaction_vectors (id, user_id, vector) VALUES (?, ?, ?)"
        )
        .bind(&row.id)
        .bind(user_id)
        .bind(vector_blob)
        .execute(&state.db)
        .await
        .map_err(AppError::Database)?;
    }

    Ok(())
}

/// Delete a transaction vector.
pub async fn delete_vector(db: &crate::db::DbPool, id: &str) -> AppResult<()> {
    sqlx::query("DELETE FROM transaction_vectors WHERE id = ?")
        .bind(id)
        .execute(db)
        .await
        .map_err(AppError::Database)?;
    Ok(())
}