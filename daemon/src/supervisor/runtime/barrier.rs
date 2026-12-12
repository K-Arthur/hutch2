use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use super::lock;

pub(crate) struct ExitBarrier {
    remaining: Mutex<usize>,
    changed: Condvar,
}

impl ExitBarrier {
    pub(crate) fn new(count: usize) -> Self {
        Self {
            remaining: Mutex::new(count),
            changed: Condvar::new(),
        }
    }

    pub(crate) fn reader_done(&self) {
        let mut remaining = lock(&self.remaining);
        *remaining = remaining.saturating_sub(1);
        self.changed.notify_all();
    }

    pub(crate) fn wait(&self, timeout: Duration) {
        let mut remaining = lock(&self.remaining);
        let deadline = Instant::now() + timeout;
        while *remaining > 0 {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let outcome = self
                .changed
                .wait_timeout(remaining, deadline - now)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            remaining = outcome.0;
        }
    }
}
