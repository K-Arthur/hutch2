//! In-memory mail state events with a monotonic cursor for `/v1/mail/events`.
//! Records are bounded and carry no secrets or message bodies.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use crate::json::Json;

const KEEP: usize = 512;

pub struct MailEvents {
    inner: Mutex<VecDeque<(u64, Json)>>,
    changed: Condvar,
    next_seq: AtomicU64,
}

impl MailEvents {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(VecDeque::new()),
            changed: Condvar::new(),
            next_seq: AtomicU64::new(1),
        }
    }

    /// Publish one named event and return its sequence number.
    pub fn publish(&self, kind: &str, data: Json) -> u64 {
        let seq = self.next_seq.fetch_add(1, Ordering::SeqCst);
        let event = Json::object(vec![
            ("seq", Json::from(seq)),
            ("type", Json::string(kind)),
            ("at", Json::string(crate::time::now_rfc3339())),
            ("data", data),
        ]);
        let mut guard = lock(&self.inner);
        guard.push_back((seq, event));
        while guard.len() > KEEP {
            guard.pop_front();
        }
        self.changed.notify_all();
        seq
    }

    /// Return events with a sequence greater than `after`, bounded to `limit`.
    pub fn since(&self, after: u64, limit: usize) -> Vec<(u64, Json)> {
        let guard = lock(&self.inner);
        guard
            .iter()
            .filter(|(seq, _)| *seq > after)
            .take(limit)
            .cloned()
            .collect()
    }

    /// Wait until an event arrives after `after` or the timeout elapses.
    pub fn wait(&self, after: u64, timeout: Duration) -> Vec<(u64, Json)> {
        let deadline = std::time::Instant::now() + timeout;
        let mut guard = lock(&self.inner);
        loop {
            if guard.iter().any(|(seq, _)| *seq > after) {
                return guard
                    .iter()
                    .filter(|(seq, _)| *seq > after)
                    .cloned()
                    .collect();
            }
            let now = std::time::Instant::now();
            if now >= deadline {
                return Vec::new();
            }
            let (next, _) = self
                .changed
                .wait_timeout(guard, deadline - now)
                .unwrap_or_else(|error| error.into_inner());
            guard = next;
        }
    }
}

impl Default for MailEvents {
    fn default() -> Self {
        Self::new()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_ordered_bounded_and_wait_for_new_ones() {
        let events = MailEvents::new();
        let first = events.publish("mail.account.state", Json::object(vec![]));
        let second = events.publish("mail.action.applied", Json::object(vec![]));
        assert_eq!(first, 1);
        assert_eq!(second, 2);
        assert_eq!(events.since(0, 10).len(), 2);
        assert_eq!(events.since(1, 10)[0].0, 2);
        assert!(events.wait(2, Duration::from_millis(10)).is_empty());
    }
}
