//! Maintained approval reads and append notifications over the transcript store.

use std::sync::MutexGuard;

use crate::json::Json;
use crate::policy::{Approval, ApprovalState};

use super::{AppendListener, Store};

impl Store {
    /// Look up one approval from the maintained projection in O(1).
    pub fn approval(&self, approval_id: &str, now: &str) -> Option<Approval> {
        self.lock().approvals.get(approval_id, now)
    }

    /// List approvals from the maintained state buckets, never re-reading the
    /// transcript for each request.
    pub fn approvals(&self, state: Option<ApprovalState>, now: &str) -> Vec<Approval> {
        self.lock().approvals.all(state, now)
    }

    /// True when a terminal approval record already exists for this id.
    pub fn approval_resolved(&self, approval_id: &str) -> bool {
        self.lock().approvals.resolved(approval_id)
    }

    /// Pending approvals (including due expiries) and proposals awaiting a
    /// terminal disposition, for the gate's reconcile pass.
    pub fn reconcile_approvals(&self, now: &str) -> Vec<Approval> {
        self.lock().approvals.reconcile_candidates(now)
    }

    /// Maintained unmapped scheduler/watcher/digest/brief records, in append
    /// order, so the scheduler idle tick does not re-read the full transcript.
    pub fn scheduler_records(&self) -> Vec<Json> {
        self.lock().scheduler_records.clone()
    }

    /// Whether a run has ended, without projecting its records. Returns
    /// `None` when the run never started in this store.
    pub fn run_terminal(&self, run_id: &str) -> Option<bool> {
        let inner = self.lock();
        if inner.ended.contains(run_id) {
            Some(true)
        } else if inner.started.contains(run_id) {
            Some(false)
        } else {
            None
        }
    }

    /// Register a listener called after each successful append, in store
    /// order. Listeners must not call back into the store.
    pub fn on_append(&self, listener: AppendListener) {
        self.lock_listeners().push(listener);
    }

    pub(super) fn notify_append(&self, record: &Json) {
        let listeners = self.lock_listeners().clone();
        for listener in listeners {
            listener(record);
        }
    }

    fn lock_listeners(&self) -> MutexGuard<'_, Vec<AppendListener>> {
        match self.listeners.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}
