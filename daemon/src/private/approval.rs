use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use hutch_policy::{Money, is_expired};

use crate::policy::{Approval, ApprovalState};
use crate::time::now_rfc3339;

use super::PrivateRuns;

impl PrivateRuns {
    pub fn enqueue_approval(&self, approval: Approval) {
        let mut state = self.lock();
        state.approvals.insert(approval.id.clone(), approval);
        state.generation = state.generation.wrapping_add(1);
        drop(state);
        self.changed.notify_all();
    }

    pub fn has_approval(&self, approval_id: &str) -> bool {
        self.lock().approvals.contains_key(approval_id)
    }

    pub fn approval(&self, approval_id: &str) -> Option<Approval> {
        self.lock().approvals.get(approval_id).cloned()
    }

    pub fn approvals(&self, filter: Option<ApprovalState>) -> Vec<Approval> {
        let state = self.lock();
        let mut approvals: Vec<Approval> = state
            .approvals
            .values()
            .filter(|approval| filter.is_none_or(|wanted| approval.state == wanted))
            .cloned()
            .collect();
        approvals.sort_by(|left, right| left.requested_at.cmp(&right.requested_at));
        approvals
    }

    pub fn decide(
        &self,
        approval_id: &str,
        decision: &str,
        decided_by: &str,
    ) -> Result<Approval, String> {
        if decision == "approve_class" {
            return Err(
                "a standing rule would outlive a private run; approve once or deny".to_string(),
            );
        }
        if !matches!(decision, "approve_once" | "deny") {
            return Err(format!("unknown approval decision {decision}"));
        }
        let mut state = self.lock();
        let terminal = state
            .runs
            .get(
                state
                    .approvals
                    .get(approval_id)
                    .map(|approval| approval.run_id.as_str())
                    .unwrap_or(""),
            )
            .map(|run| run.state.terminal())
            .unwrap_or(true);
        let Some(approval) = state.approvals.get_mut(approval_id) else {
            return Err(format!("unknown approval {approval_id}"));
        };
        if approval.state != ApprovalState::Pending {
            return Err(format!(
                "approval {approval_id} is already {}",
                approval.state.as_str()
            ));
        }
        if terminal {
            withdraw(approval, "run ended before a decision");
            return Err(format!(
                "approval {approval_id} was withdrawn: its run already ended"
            ));
        }
        approval.state = if decision == "deny" {
            ApprovalState::Denied
        } else {
            ApprovalState::Approved
        };
        approval.decision = Some(decision.to_string());
        approval.decided_at = Some(now_rfc3339());
        approval.decided_by = Some(decided_by.to_string());
        redact(approval);
        let decided = approval.clone();
        state.generation = state.generation.wrapping_add(1);
        drop(state);
        self.changed.notify_all();
        Ok(decided)
    }

    pub fn wait_for(
        &self,
        approval_id: &str,
        ttl_seconds: u32,
        shutdown: &AtomicBool,
    ) -> Result<Approval, String> {
        let deadline = Instant::now() + Duration::from_secs(u64::from(ttl_seconds));
        let mut state = self.lock();
        loop {
            let Some(approval) = state.approvals.get(approval_id).cloned() else {
                return Err(format!("unknown approval {approval_id}"));
            };
            if !approval.is_pending() {
                return Ok(approval);
            }
            if shutdown.load(Ordering::SeqCst) {
                let result = withdraw_by_id(&mut state, approval_id, "daemon stopped");
                return Ok(signal(self, &mut state, result));
            }
            if state
                .runs
                .get(&approval.run_id)
                .map(|run| run.state.terminal())
                .unwrap_or(true)
            {
                let result = withdraw_by_id(&mut state, approval_id, "run ended before a decision");
                return Ok(signal(self, &mut state, result));
            }
            if Instant::now() >= deadline || is_expired(&approval.expires_at, &now_rfc3339()) {
                let result = expire_by_id(&mut state, approval_id);
                return Ok(signal(self, &mut state, result));
            }
            let pause = wait_pause(deadline, &approval.expires_at);
            let (guard, _) = self
                .changed
                .wait_timeout(state, pause)
                .map_err(|error| error.to_string())?;
            state = guard;
        }
    }

    pub fn withdraw_run(&self, run_id: &str, reason: &str) -> Result<(), String> {
        let mut state = self.lock();
        let pending: Vec<String> = state
            .approvals
            .values()
            .filter(|approval| approval.run_id == run_id && approval.is_pending())
            .map(|approval| approval.id.clone())
            .collect();
        for id in &pending {
            if let Some(approval) = state.approvals.get_mut(id) {
                withdraw(approval, reason);
            }
        }
        if !pending.is_empty() {
            state.generation = state.generation.wrapping_add(1);
            drop(state);
            self.changed.notify_all();
            return Ok(());
        }
        drop(state);
        Ok(())
    }

    pub fn withdraw_all(&self, reason: &str) {
        let mut state = self.lock();
        let pending: Vec<String> = state
            .approvals
            .values()
            .filter(|approval| approval.is_pending())
            .map(|approval| approval.id.clone())
            .collect();
        for id in &pending {
            if let Some(approval) = state.approvals.get_mut(id) {
                withdraw(approval, reason);
            }
        }
        if !pending.is_empty() {
            state.generation = state.generation.wrapping_add(1);
            drop(state);
            self.changed.notify_all();
        }
    }

    pub fn approval_generation(&self) -> u64 {
        self.lock().generation
    }

    pub fn wait_for_approval_change(&self, seen: u64, timeout: Duration) {
        let state = self.lock();
        if state.generation != seen {
            return;
        }
        let _ = self.changed.wait_timeout(state, timeout);
    }
}

fn signal(runs: &PrivateRuns, state: &mut super::State, approval: Approval) -> Approval {
    state.generation = state.generation.wrapping_add(1);
    runs.changed.notify_all();
    approval
}

fn wait_pause(deadline: Instant, expires_at: &str) -> Duration {
    let remaining = deadline.saturating_duration_since(Instant::now());
    let expiry = crate::time::duration_until(expires_at).unwrap_or(remaining);
    let pause = remaining.min(expiry);
    if pause.is_zero() {
        Duration::from_millis(1)
    } else {
        pause
    }
}

fn withdraw_by_id(state: &mut super::State, approval_id: &str, reason: &str) -> Approval {
    let approval = state
        .approvals
        .get_mut(approval_id)
        .expect("approval is present");
    withdraw(approval, reason);
    approval.clone()
}

fn expire_by_id(state: &mut super::State, approval_id: &str) -> Approval {
    let approval = state
        .approvals
        .get_mut(approval_id)
        .expect("approval is present");
    approval.state = ApprovalState::Expired;
    approval.decided_at = Some(now_rfc3339());
    redact(approval);
    approval.clone()
}

pub(super) fn withdraw(approval: &mut Approval, reason: &str) {
    approval.state = ApprovalState::Withdrawn;
    approval.decided_at = Some(now_rfc3339());
    approval.decision = None;
    redact(approval);
    approval.policy_reason = Some(reason.to_string());
}

fn redact(approval: &mut Approval) {
    approval.target_value.clear();
    approval.command = None;
    approval.summary.clear();
    approval.summary_truncated = false;
    approval.source_approval_id.clear();
    approval.correlated_tool_call_id = None;
    approval.policy_reason = None;
    approval.decision_id = None;
    approval.intent_flag = None;
    approval.options.clear();
    approval.cost_so_far = Money::unknown();
    approval.kind = None;
    approval.computer = None;
}
