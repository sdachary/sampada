//! Job queue utilities.

use crate::error::{AppError, AppResult};
use serde::Serialize;
use worker::{Env, Queue};

/// Enqueue a job to a named queue.
pub async fn enqueue<T: Serialize>(env: &Env, queue_name: &str, payload: T) -> AppResult<()> {
    let queue: Queue = env.queue(queue_name).map_err(|e| AppError::Internal(format!("Queue not found: {:?}", e)))?;
    queue.send(payload).await.map_err(|e| AppError::Internal(format!("Failed to enqueue: {:?}", e)))?;
    Ok(())
}