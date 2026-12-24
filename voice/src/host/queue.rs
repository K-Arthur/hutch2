//! Bounded TTS job queue with instant flush on barge-in/interrupt.
//!
//! Dropping stale-epoch jobs before refusing new ones ensures the host event
//! loop never blocks when a burst of assistant text arrives.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};

use crate::host::shared::{TtsJob, lock};

pub const DEFAULT_TTS_QUEUE_CAPACITY: usize = 64;

struct QueueInner {
    jobs: VecDeque<TtsJob>,
    closed: bool,
}

pub struct TtsJobQueue {
    inner: Mutex<QueueInner>,
    ready: Condvar,
    capacity: usize,
}

impl TtsJobQueue {
    pub fn new(capacity: usize) -> Self {
        Self {
            inner: Mutex::new(QueueInner {
                jobs: VecDeque::with_capacity(capacity.max(1)),
                closed: false,
            }),
            ready: Condvar::new(),
            capacity: capacity.max(1),
        }
    }

    /// Enqueue a job without blocking. If full, evicts jobs from older epochs
    /// first; returns `false` if still full or closed.
    pub fn push(&self, job: TtsJob, current_epoch: u64) -> bool {
        let mut guard = lock(&self.inner);
        if guard.closed {
            return false;
        }
        if guard.jobs.len() >= self.capacity {
            guard
                .jobs
                .retain(|queued| job_epoch(queued) >= current_epoch);
        }
        if guard.jobs.len() >= self.capacity {
            return false;
        }
        guard.jobs.push_back(job);
        self.ready.notify_one();
        true
    }

    /// Block until a job is available or the queue is closed and empty.
    pub fn pop(&self) -> Option<TtsJob> {
        let mut guard = lock(&self.inner);
        loop {
            if let Some(job) = guard.jobs.pop_front() {
                return Some(job);
            }
            if guard.closed {
                return None;
            }
            guard = match self.ready.wait(guard) {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
        }
    }

    /// Immediately drop all pending jobs (used on interrupt/barge-in/stop).
    pub fn clear(&self) {
        lock(&self.inner).jobs.clear();
    }

    pub fn close(&self) {
        let mut guard = lock(&self.inner);
        guard.closed = true;
        guard.jobs.clear();
        self.ready.notify_all();
    }
}

fn job_epoch(job: &TtsJob) -> u64 {
    match job {
        TtsJob::Speak { epoch, .. } | TtsJob::EndUtterance { epoch, .. } => *epoch,
    }
}
