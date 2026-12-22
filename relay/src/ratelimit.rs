//! Per-endpoint in-memory rate limits.
//!
//! Buckets are keyed by a hash of the sealed endpoint token, never the token
//! itself, and the map is bounded and pruned. Nothing is persisted.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX_BUCKETS: usize = 1024;
const STALE_AFTER: Duration = Duration::from_secs(300);

struct Bucket {
    tokens: f64,
    last: Instant,
}

pub struct RateLimiter {
    per_minute: u32,
    buckets: Mutex<HashMap<u64, Bucket>>,
}

impl RateLimiter {
    pub fn new(per_minute: u32) -> Self {
        Self {
            per_minute: per_minute.max(1),
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Return true when the endpoint may proceed, consuming one token.
    pub fn allow(&self, endpoint_key: &str) -> bool {
        let key = hash_key(endpoint_key);
        let now = Instant::now();
        let Ok(mut buckets) = self.buckets.lock() else {
            return false;
        };
        prune(&mut buckets, now);
        let capacity = f64::from(self.per_minute);
        let bucket = buckets.entry(key).or_insert(Bucket {
            tokens: capacity,
            last: now,
        });
        let elapsed = now.saturating_duration_since(bucket.last).as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * capacity / 60.0).min(capacity);
        bucket.last = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

fn hash_key(endpoint_key: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    endpoint_key.hash(&mut hasher);
    hasher.finish()
}

fn prune(buckets: &mut HashMap<u64, Bucket>, now: Instant) {
    if buckets.len() < MAX_BUCKETS {
        return;
    }
    buckets.retain(|_, bucket| now.saturating_duration_since(bucket.last) < STALE_AFTER);
    if buckets.len() >= MAX_BUCKETS {
        buckets.clear();
    }
}
