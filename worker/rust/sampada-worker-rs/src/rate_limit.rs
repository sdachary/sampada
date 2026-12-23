//! Rate limiter implementation.

use std::sync::Mutex;

/// 1-minute fixed window in milliseconds (wasm-safe clock).
const WINDOW_MS: u64 = 60_000;

pub struct RateLimiter {
    limit: u32,
    attempts: Mutex<std::collections::HashMap<String, (u32, u64)>>,
}

impl RateLimiter {
    pub fn new(limit: u32) -> Self {
        Self {
            limit,
            attempts: Mutex::new(std::collections::HashMap::new()),
        }
    }

    pub fn allow(&self, key: &str) -> bool {
        let mut attempts = self.attempts.lock().unwrap();
        let now = crate::util::now_ms();
        let entry = attempts.entry(key.to_string()).or_insert((0, now));

        if now.saturating_sub(entry.1) > WINDOW_MS {
            entry.0 = 1;
            entry.1 = now;
            true
        } else {
            entry.0 += 1;
            entry.0 <= self.limit
        }
    }
}
