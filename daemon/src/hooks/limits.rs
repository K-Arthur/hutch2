//! A sliding one-minute window per key. Kept in memory: a restart clears
//! it, which at worst lets one more minute's worth of deliveries through.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(60);
/// Paths remembered at once; the oldest window is dropped past this, so a
/// caller cycling through made-up paths cannot grow memory without bound.
const MAX_KEYS: usize = 1_024;

#[derive(Default)]
pub struct Limiter {
    windows: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl Limiter {
    /// `Ok(())` and counts the call, or `Err(seconds)` until the next slot.
    pub fn admit(&self, key: &str, per_minute: usize, now: Instant) -> Result<(), u64> {
        let mut windows = self
            .windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !windows.contains_key(key) && windows.len() >= MAX_KEYS {
            let oldest = windows
                .iter()
                .min_by_key(|(_, times)| times.back().copied())
                .map(|(name, _)| name.clone());
            if let Some(oldest) = oldest {
                windows.remove(&oldest);
            }
        }
        let times = windows.entry(key.to_string()).or_default();
        while times
            .front()
            .is_some_and(|first| now.duration_since(*first) >= WINDOW)
        {
            times.pop_front();
        }
        if times.len() >= per_minute {
            let first = times.front().copied().unwrap_or(now);
            let wait = WINDOW.saturating_sub(now.duration_since(first));
            return Err(wait.as_secs().max(1));
        }
        times.push_back(now);
        Ok(())
    }
}
