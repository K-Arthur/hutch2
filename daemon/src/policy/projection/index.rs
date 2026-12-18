use std::collections::{BTreeMap, HashMap, HashSet};

use hutch_policy::is_expired;

use crate::json::Json;

use super::super::queue::{Approval, ApprovalState};

mod observe;
#[cfg(test)]
mod tests;

#[derive(Clone, Default)]
struct DecisionRecord {
    decision: String,
    decided_at: Option<String>,
    standing_rule_id: Option<String>,
    decided_by: Option<String>,
}

#[derive(Clone, Default)]
struct PolicyMeta {
    reason: Option<String>,
    decision_id: Option<String>,
    state: Option<String>,
    terminal: Option<ApprovalState>,
}

#[derive(Clone)]
struct Entry {
    approval: Approval,
    order: u64,
    payload_reason: Option<String>,
    payload_decision_id: Option<String>,
}

/// Incrementally maintained projection of approval records. The store observes
/// each appended record in order; lookups are by approval id and filtered
/// listings read only the matching state bucket, never the full history.
#[derive(Default)]
pub(crate) struct ApprovalIndex {
    decisions: HashMap<String, DecisionRecord>,
    meta: HashMap<String, PolicyMeta>,
    flags: HashMap<String, String>,
    backends: HashMap<String, String>,
    entries: HashMap<String, Entry>,
    all: BTreeMap<u64, String>,
    buckets: [BTreeMap<u64, String>; 5],
    next_order: u64,
    resolved: HashSet<String>,
    disposed: HashSet<String>,
}

impl ApprovalIndex {
    /// Look up one approval by id and resolve its effective state at `now`.
    pub(crate) fn get(&self, approval_id: &str, now: &str) -> Option<Approval> {
        self.entries
            .get(approval_id)
            .map(|entry| resolved_now(entry.approval.clone(), now))
    }

    /// List approvals, reading only the state bucket(s) needed for the filter.
    pub(crate) fn all(&self, state: Option<ApprovalState>, now: &str) -> Vec<Approval> {
        match state {
            None => self
                .all
                .values()
                .filter_map(|id| self.get(id, now))
                .collect(),
            Some(ApprovalState::Pending) => self.filtered(
                &[slot(ApprovalState::Pending)],
                now,
                Some(ApprovalState::Pending),
            ),
            Some(ApprovalState::Expired) => self.filtered(
                &[slot(ApprovalState::Pending), slot(ApprovalState::Expired)],
                now,
                Some(ApprovalState::Expired),
            ),
            Some(wanted) => self.filtered(&[slot(wanted)], now, Some(wanted)),
        }
    }

    /// True when a terminal record (decision, expiry, withdrawal or legacy
    /// terminal state) has already been written for this approval.
    pub(crate) fn resolved(&self, approval_id: &str) -> bool {
        self.resolved.contains(approval_id)
    }

    /// Candidates the gate reconciles: every base-pending approval (including
    /// one whose time expiry is now due) plus proposals awaiting terminal
    /// disposition. Long-decided approvals are never scanned.
    pub(crate) fn reconcile_candidates(&self, now: &str) -> Vec<Approval> {
        let mut out = Vec::new();
        for id in self.buckets[slot(ApprovalState::Pending)].values() {
            if let Some(approval) = self.get(id, now) {
                out.push(approval);
            }
        }
        for state in [ApprovalState::Expired, ApprovalState::Withdrawn] {
            for id in self.buckets[slot(state)].values() {
                if self.disposed.contains(id) {
                    continue;
                }
                if let Some(entry) = self.entries.get(id)
                    && entry.approval.is_proposal()
                {
                    out.push(entry.approval.clone());
                }
            }
        }
        out
    }

    fn filtered(&self, slots: &[usize], now: &str, wanted: Option<ApprovalState>) -> Vec<Approval> {
        let mut rows: Vec<(u64, Approval)> = Vec::new();
        for index in slots {
            for (order, id) in &self.buckets[*index] {
                if let Some(approval) = self.get(id, now)
                    && wanted.is_none_or(|state| approval.state == state)
                {
                    rows.push((*order, approval));
                }
            }
        }
        rows.sort_by_key(|(order, _)| *order);
        rows.into_iter().map(|(_, approval)| approval).collect()
    }

    fn insert_entry(
        &mut self,
        id: &str,
        approval: Approval,
        payload_reason: Option<String>,
        payload_decision_id: Option<String>,
    ) {
        let order = self.next_order;
        self.next_order += 1;
        self.entries.insert(
            id.to_string(),
            Entry {
                approval,
                order,
                payload_reason,
                payload_decision_id,
            },
        );
        self.all.insert(order, id.to_string());
        self.buckets[slot(ApprovalState::Pending)].insert(order, id.to_string());
        self.refresh(id);
    }

    fn refresh(&mut self, id: &str) {
        let Some(entry_ref) = self.entries.get(id) else {
            return;
        };
        let order = entry_ref.order;
        let old_state = entry_ref.approval.state;
        let run_id = entry_ref.approval.run_id.clone();
        let payload_reason = entry_ref.payload_reason.clone();
        let payload_decision_id = entry_ref.payload_decision_id.clone();
        let decision = self.decisions.get(id).cloned();
        let meta = self.meta.get(id).cloned();
        let backend = self
            .backends
            .get(&run_id)
            .cloned()
            .unwrap_or_else(|| "zeroclaw".to_string());
        let flag = self.flags.get(id).cloned();
        let new_state = base_state(decision.as_ref(), meta.as_ref());
        let Some(entry) = self.entries.get_mut(id) else {
            return;
        };
        entry.approval.state = new_state;
        entry.approval.backend = backend;
        entry.approval.decision = decision.as_ref().map(|item| item.decision.clone());
        entry.approval.decided_at = decision.as_ref().and_then(|item| item.decided_at.clone());
        entry.approval.decided_by = decision.as_ref().and_then(|item| item.decided_by.clone());
        entry.approval.standing_rule_id = decision
            .as_ref()
            .and_then(|item| item.standing_rule_id.clone());
        entry.approval.policy_reason =
            payload_reason.or_else(|| meta.as_ref().and_then(|m| m.reason.clone()));
        entry.approval.decision_id =
            payload_decision_id.or_else(|| meta.as_ref().and_then(|m| m.decision_id.clone()));
        entry.approval.intent_flag = flag;
        if old_state != new_state {
            self.buckets[slot(old_state)].remove(&order);
            self.buckets[slot(new_state)].insert(order, id.to_string());
        }
    }
}

fn resolved_now(mut approval: Approval, now: &str) -> Approval {
    if approval.state == ApprovalState::Pending && is_expired(&approval.expires_at, now) {
        approval.state = ApprovalState::Expired;
    }
    approval
}

fn base_state(decision: Option<&DecisionRecord>, policy: Option<&PolicyMeta>) -> ApprovalState {
    if let Some(decision) = decision {
        return if decision.decision == "deny" {
            ApprovalState::Denied
        } else {
            ApprovalState::Approved
        };
    }
    if let Some(state) = policy.and_then(|meta| meta.terminal) {
        return state;
    }
    match policy.and_then(|meta| meta.state.as_deref()) {
        Some("withdrawn") => ApprovalState::Withdrawn,
        Some("expired") => ApprovalState::Expired,
        _ => ApprovalState::Pending,
    }
}

fn slot(state: ApprovalState) -> usize {
    match state {
        ApprovalState::Pending => 0,
        ApprovalState::Approved => 1,
        ApprovalState::Denied => 2,
        ApprovalState::Expired => 3,
        ApprovalState::Withdrawn => 4,
    }
}

fn park_time(record: &Json, payload: &Json) -> String {
    string_option(payload, "requested_at").unwrap_or_else(|| {
        record
            .get("occurred_at")
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_string()
    })
}

fn nested_text(value: &Json, parent: &str, key: &str) -> String {
    text(value.get(parent).unwrap_or(&Json::Null), key)
}

fn string_option(value: &Json, key: &str) -> Option<String> {
    value.get(key).and_then(Json::as_str).map(str::to_string)
}

fn approval_options(payload: &Json) -> Vec<String> {
    payload
        .get("options")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn text(value: &Json, key: &str) -> String {
    value
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string()
}
