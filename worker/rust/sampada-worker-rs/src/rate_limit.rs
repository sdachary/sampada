//! Rate limiter implementation.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct RateLimiter {
    limit: u32,
    window: Duration,
    attempts: Mutex<std::collections::HashMap<String, (u32, Instant)>>,
}

impl RateLimiter {
    pub fn new(limit: u32) -> Self {
        Self {
            limit,
            window: Duration::from_secs(60),
            attempts: Mutex::new(std::collections::HashMap::new()),
        }
    }
    
    pub fn allow(&self, key: &str) -> bool {
        let mut attempts = self.attempts.lock().unwrap();
        let now = Instant::now();
        let entry = attempts.entry(key.to_string()).or_insert((0, now));
        
        if now.duration_since(entry.1) > self.window {
            entry.0 = 1;
            entry.1 = now;
            true
        } else {
            entry.0 += 1;
            entry.0 <= self.limit
        }
    }
}