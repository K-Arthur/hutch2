//! Aggregate-only metrics. No ids, endpoints, paths, providers-per-token or
//! other identifying labels appear in the exposed text.

use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Default)]
pub struct Metrics {
    pushes_total: AtomicU64,
    pushes_ok: AtomicU64,
    pushes_gone: AtomicU64,
    pushes_failed: AtomicU64,
    rate_limited: AtomicU64,
    registrations: AtomicU64,
    invalid: AtomicU64,
}

impl Metrics {
    pub fn record_push(&self, result: PushOutcome) {
        self.pushes_total.fetch_add(1, Ordering::Relaxed);
        match result {
            PushOutcome::Ok => self.pushes_ok.fetch_add(1, Ordering::Relaxed),
            PushOutcome::Gone => self.pushes_gone.fetch_add(1, Ordering::Relaxed),
            PushOutcome::Failed => self.pushes_failed.fetch_add(1, Ordering::Relaxed),
        };
    }

    pub fn record_rate_limited(&self) {
        self.rate_limited.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_registration(&self) {
        self.registrations.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_invalid(&self) {
        self.invalid.fetch_add(1, Ordering::Relaxed);
    }

    pub fn render(&self) -> String {
        format!(
            "hutch_relay_up 1\nhutch_relay_pushes_total {}\nhutch_relay_pushes_ok_total {}\nhutch_relay_pushes_gone_total {}\nhutch_relay_pushes_failed_total {}\nhutch_relay_rate_limited_total {}\nhutch_relay_registrations_total {}\nhutch_relay_invalid_total {}\n",
            self.pushes_total.load(Ordering::Relaxed),
            self.pushes_ok.load(Ordering::Relaxed),
            self.pushes_gone.load(Ordering::Relaxed),
            self.pushes_failed.load(Ordering::Relaxed),
            self.rate_limited.load(Ordering::Relaxed),
            self.registrations.load(Ordering::Relaxed),
            self.invalid.load(Ordering::Relaxed),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushOutcome {
    Ok,
    Gone,
    Failed,
}
