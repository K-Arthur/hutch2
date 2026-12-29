mod approval;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use hutch_policy::{Money, is_expired};

use crate::json::Json;
use crate::store::{EventType, RecordDraft, Source, Store, payload};

use super::bridge;

pub use approval::{Approval, ApprovalState};

pub struct ParkRequest {
    pub approval_id: String,
    pub run_id: String,
    pub session_id: Option<String>,
    pub action_class: String,
    pub action_tool: String,
    pub target_kind: String,
    pub target_value: String,
    pub kind: Option<String>,
    pub computer: Option<Json>,
    pub command: Option<String>,
    pub summary: String,
    pub summary_truncated: bool,
    pub cost_so_far: Money,
    pub source_approval_id: String,
    pub correlated_tool_call_id: Option<String>,
    pub options: Vec<String>,
    pub requested_at: String,
    pub expires_at: String,
    pub decision_id: String,
    pub policy_reason: String,
}

pub struct PolicyQueue {
    store: Arc<Store>,
    inner: Arc<QueueInner>,
}

struct QueueInner {
    wait_lock: Mutex<u64>,
    changed: Condvar,
    transition: Mutex<()>,
}

impl PolicyQueue {
    pub fn new(store: Arc<Store>) -> Self {
        let inner = Arc::new(QueueInner {
            wait_lock: Mutex::new(0),
            changed: Condvar::new(),
            transition: Mutex::new(()),
        });
        let listener_inner = Arc::clone(&inner);
        store.on_append(Arc::new(move |record| {
            if record_affects_waiters(record) {
                let mut generation = lock(&listener_inner.wait_lock);
                *generation = generation.wrapping_add(1);
                listener_inner.changed.notify_all();
            }
        }));
        Self { store, inner }
    }

    pub fn store(&self) -> &Arc<Store> {
        &self.store
    }

    pub fn enqueue(&self, request: ParkRequest) -> Result<Approval, String> {
        let options = request
            .options
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        let payload = payload::approval_requested(&payload::ApprovalRequested {
            approval_id: &request.approval_id,
            source_approval_id: &request.source_approval_id,
            correlated_tool_call_id: request.correlated_tool_call_id.as_deref(),
            action_class: &request.action_class,
            action_tool: &request.action_tool,
            target_kind: &request.target_kind,
            target_value: &request.target_value,
            kind: request.kind.as_deref(),
            computer: request.computer.as_ref(),
            command: request.command.as_deref(),
            summary: &request.summary,
            summary_truncated: request.summary_truncated,
            cost_so_far: bridge::payload_money(request.cost_so_far),
            options,
            expires_at: &request.expires_at,
            policy_reason: Some(&request.policy_reason),
            decision_id: Some(&request.decision_id),
            requested_at: Some(&request.requested_at),
        });
        let mut draft = RecordDraft::new(
            EventType::ApprovalRequested,
            request.run_id.clone(),
            request.requested_at.clone(),
            Source::hutch("policy"),
            payload,
        );
        if let Some(session_id) = request.session_id {
            draft = draft.with_session(session_id);
        }
        self.store
            .append(draft)
            .map_err(|error| error.to_string())?;
        self.get(&request.approval_id)?
            .ok_or_else(|| "approval was not projected after enqueue".to_string())
    }

    pub fn get(&self, approval_id: &str) -> Result<Option<Approval>, String> {
        Ok(self
            .store
            .approval(approval_id, &crate::time::now_rfc3339()))
    }

    pub fn all(&self, state: Option<ApprovalState>) -> Result<Vec<Approval>, String> {
        Ok(self.store.approvals(state, &crate::time::now_rfc3339()))
    }

    pub(crate) fn reconcile_candidates(&self, now: &str) -> Result<Vec<Approval>, String> {
        Ok(self.store.reconcile_approvals(now))
    }

    pub fn decide(
        &self,
        approval_id: &str,
        decision: &str,
        decided_by: &str,
    ) -> Result<Approval, String> {
        self.decide_with_rule(approval_id, decision, decided_by, None)
    }

    pub fn decide_with_rule(
        &self,
        approval_id: &str,
        decision: &str,
        decided_by: &str,
        standing_rule_id: Option<&str>,
    ) -> Result<Approval, String> {
        if !matches!(
            decision,
            "approve_once" | "approve_class" | "allow_run" | "deny"
        ) {
            return Err(format!("unknown approval decision {decision}"));
        }
        let _guard = lock(&self.inner.transition);
        let approval = self
            .get(approval_id)?
            .ok_or_else(|| format!("unknown approval {approval_id}"))?;
        match approval.state {
            ApprovalState::Pending => {}
            ApprovalState::Expired => {
                return Err(format!("approval {approval_id} expired; it fails closed"));
            }
            other => {
                return Err(format!(
                    "approval {approval_id} is already {}",
                    other.as_str()
                ));
            }
        }
        if !approval.outlives_run() && self.run_ended(&approval)? {
            self.record_state_locked(&approval, "withdrawn", "run ended before a decision")?;
            return Err(format!(
                "approval {approval_id} was withdrawn: its run already ended"
            ));
        }
        let now = crate::time::now_rfc3339();
        let payload = payload::approval_decided(&payload::ApprovalDecided {
            approval_id,
            decision,
            option_id: decision,
            decided_by,
            decided_at: &now,
            standing_rule_id,
        });
        let mut draft = RecordDraft::new(
            EventType::ApprovalDecided,
            approval.run_id.clone(),
            now.clone(),
            Source::hutch("policy"),
            payload,
        );
        if let Some(session_id) = approval.session_id.clone() {
            draft = draft.with_session(session_id);
        }
        self.store
            .append(draft)
            .map_err(|error| error.to_string())?;
        self.get(approval_id)?
            .ok_or_else(|| format!("approval {approval_id} disappeared"))
    }

    pub fn wait_for(
        &self,
        approval_id: &str,
        ttl_seconds: u32,
        shutdown: &AtomicBool,
    ) -> Result<Approval, String> {
        let deadline = Instant::now() + Duration::from_secs(u64::from(ttl_seconds));
        loop {
            let generation = self.generation();
            let now = crate::time::now_rfc3339();
            let approval = self
                .store
                .approval(approval_id, &now)
                .ok_or_else(|| format!("unknown approval {approval_id}"))?;
            if !approval.is_pending() {
                if self.store.approval_resolved(approval_id) {
                    return Ok(approval);
                }
                let (state, reason) = match approval.state {
                    ApprovalState::Expired => ("expired", "approval timeout; fail closed"),
                    _ => ("withdrawn", "run ended before a decision"),
                };
                self.record_state(&approval, state, reason)?;
                return self.require(approval_id);
            }
            if shutdown.load(Ordering::SeqCst) {
                self.record_state(&approval, "withdrawn", "daemon stopped")?;
                return self.require(approval_id);
            }
            if !approval.outlives_run() && self.run_ended(&approval)? {
                self.record_state(&approval, "withdrawn", "run ended before a decision")?;
                return self.require(approval_id);
            }
            if Instant::now() >= deadline
                || is_expired(&approval.expires_at, &crate::time::now_rfc3339())
            {
                self.record_state(&approval, "expired", "approval timeout; fail closed")?;
                return self.require(approval_id);
            }
            let pause = pause_until(deadline, &approval.expires_at);
            self.wait_for_change(generation, pause);
        }
    }

    pub(crate) fn generation(&self) -> u64 {
        *lock(&self.inner.wait_lock)
    }

    pub(crate) fn wait_for_change(&self, seen: u64, timeout: Duration) {
        let guard = lock(&self.inner.wait_lock);
        if *guard != seen {
            return;
        }
        let _ = self.inner.changed.wait_timeout(guard, timeout);
    }

    pub fn withdraw_run(&self, run_id: &str, reason: &str) -> Result<(), String> {
        let _guard = lock(&self.inner.transition);
        let approvals = self
            .all(Some(ApprovalState::Pending))?
            .into_iter()
            .filter(|approval| approval.run_id == run_id && !approval.is_proposal())
            .collect::<Vec<_>>();
        for approval in approvals {
            self.record_state_locked(&approval, "withdrawn", reason)?;
        }
        Ok(())
    }

    pub fn withdraw_all(&self, reason: &str) -> Result<(), String> {
        let _guard = lock(&self.inner.transition);
        let approvals = self
            .all(Some(ApprovalState::Pending))?
            .into_iter()
            .filter(|approval| !approval.is_proposal())
            .collect::<Vec<_>>();
        for approval in approvals {
            self.record_state_locked(&approval, "withdrawn", reason)?;
        }
        Ok(())
    }

    pub fn record_state(
        &self,
        approval: &Approval,
        state: &str,
        reason: &str,
    ) -> Result<(), String> {
        let _guard = lock(&self.inner.transition);
        self.record_state_locked(approval, state, reason)
    }

    fn record_state_locked(
        &self,
        approval: &Approval,
        state: &str,
        reason: &str,
    ) -> Result<(), String> {
        if self.get(&approval.id)?.is_none() {
            return Err(format!("unknown approval {}", approval.id));
        }
        if self.resolved(&approval.id)? {
            return Ok(());
        }
        let event_type = match state {
            "expired" => EventType::ApprovalExpired,
            "withdrawn" => EventType::ApprovalWithdrawn,
            other => return Err(format!("unknown approval state {other}")),
        };
        let now = crate::time::now_rfc3339();
        let payload = payload::approval_terminal_state(&approval.id, state, reason);
        let mut draft = RecordDraft::new(
            event_type,
            approval.run_id.clone(),
            now,
            Source::hutch("policy"),
            payload,
        );
        if let Some(session_id) = approval.session_id.clone() {
            draft = draft.with_session(session_id);
        }
        self.store
            .append(draft)
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    fn resolved(&self, approval_id: &str) -> Result<bool, String> {
        Ok(self.store.approval_resolved(approval_id))
    }

    fn run_ended(&self, approval: &Approval) -> Result<bool, String> {
        Ok(self.store.run_terminal(&approval.run_id).unwrap_or(true))
    }

    fn require(&self, approval_id: &str) -> Result<Approval, String> {
        self.get(approval_id)?
            .ok_or_else(|| format!("approval {approval_id} disappeared"))
    }
}

fn record_affects_waiters(record: &Json) -> bool {
    let kind = record.get("type").and_then(Json::as_str);
    if matches!(
        kind,
        Some(
            "approval.requested"
                | "approval.decided"
                | "approval.expired"
                | "approval.withdrawn"
                | "run.ended"
        )
    ) {
        return true;
    }
    record.get("record_kind").and_then(Json::as_str) == Some("unmapped")
        && matches!(
            record.get("source").and_then(Json::as_str),
            Some("hutch:policy" | "hutch:intent")
        )
}

fn pause_until(deadline: Instant, expires_at: &str) -> Duration {
    let remaining = deadline.saturating_duration_since(Instant::now());
    let expiry = crate::time::duration_until(expires_at).unwrap_or(remaining);
    let pause = remaining.min(expiry);
    if pause.is_zero() {
        Duration::from_millis(1)
    } else {
        pause
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}
