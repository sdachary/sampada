//! Embedding client — Workers AI (bge-small-en-v1.5).

use crate::error::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use worker::Env;

const DIMENSION: usize = 384;
const AI_MODEL: &str = "@cf/baai/bge-small-en-v1.5";

#[derive(Debug, Serialize)]
struct AiRequest {
    text: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct AiResponse {
    data: Option<Vec<Vec<f32>>>,
    result: Option<Vec<Vec<f32>>>,
}

/// Embedding client using Workers AI.
pub struct EmbeddingClient;

impl EmbeddingClient {
    /// Create a new embedding client.
    pub fn new() -> Self {
        Self
    }

    /// Embed multiple texts, returning vectors.
    pub async fn embed_texts(&self, env: &Env, texts: Vec<String>) -> AppResult<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }

        let mut all_vectors = Vec::with_capacity(texts.len());

        // Process in chunks of 32 (Workers AI limit)
        for chunk in texts.chunks(32) {
            let vectors = self.via_workers_ai(env, chunk).await?;
            all_vectors.extend(vectors);
        }

        Ok(all_vectors)
    }

    /// Embed via Workers AI.
    async fn via_workers_ai(&self, env: &Env, texts: &[String]) -> AppResult<Vec<Vec<f32>>> {
        let ai = env.ai("AI").map_err(|e| AppError::Internal(format!("AI binding not found: {:?}", e)))?;
        let request = AiRequest {
            text: texts.to_vec(),
        };
        let response = ai.run(AI_MODEL, &request).await.map_err(|e| {
            AppError::Internal(format!("Workers AI error: {:?}", e))
        })?;
        let body: AiResponse = serde_json::from_value(response).map_err(AppError::Serialization)?;

        let vectors = body.data.or(body.result).ok_or_else(|| {
            AppError::Internal("Workers AI returned unexpected embedding shape".into())
        })?;

        if vectors.len() != texts.len() || !vectors.iter().all(|v| v.len() == DIMENSION && v.iter().all(|n| n.is_finite())) {
            return Err(AppError::Internal("Workers AI returned unexpected embedding shape".into()));
        }

        Ok(vectors)
    }
}