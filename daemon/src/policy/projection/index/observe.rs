use crate::json::Json;

use super::super::super::bridge;
use super::super::super::queue::{Approval, ApprovalState};
use super::{
    ApprovalIndex, DecisionRecord, approval_options, nested_text, park_time, string_option, text,
};

impl ApprovalIndex {
    /// Fold one transcript record into the maintained projection. Order of
    /// unrelated fields does not matter: later meta, decisions, run backends
    /// or intent flags refresh the affected approval when they arrive.
    pub(crate) fn observe(&mut self, record: &Json) {
        let kind = record.get("type").and_then(Json::as_str);
        match kind {
            Some("policy.decision") => self.observe_policy_decision(record),
            Some("approval.expired") | Some("approval.withdrawn") => self.observe_terminal(record),
            _ => self.observe_legacy_policy(record),
        }
        match kind {
            Some("approval.decided") => self.observe_decision(record),
            Some("approval.requested") => self.observe_requested(record),
            Some("run.started") => self.observe_run_started(record),
            _ => {}
        }
        self.observe_intent_flag(record);
        self.observe_disposed(record);
        self.observe_resolved(record, kind);
    }

    fn observe_requested(&mut self, record: &Json) {
        let Some(payload) = record.get("payload") else {
            return;
        };
        let Some(id) = payload.get("approval_id").and_then(Json::as_str) else {
            return;
        };
        if self.entries.contains_key(id) {
            return;
        }
        let payload_reason = string_option(payload, "policy_reason");
        let payload_decision_id = string_option(payload, "decision_id");
        let approval = requested_approval(record, payload, id, self.flags.get(id).cloned());
        self.insert_entry(id, approval, payload_reason, payload_decision_id);
    }

    fn observe_decision(&mut self, record: &Json) {
        let Some(payload) = record.get("payload") else {
            return;
        };
        let id = text(payload, "approval_id");
        self.decisions.insert(
            id.clone(),
            DecisionRecord {
                decision: text(payload, "decision"),
                decided_at: string_option(payload, "decided_at"),
                standing_rule_id: string_option(payload, "standing_rule_id"),
                decided_by: string_option(payload, "decided_by"),
            },
        );
        self.refresh(&id);
    }

    fn observe_policy_decision(&mut self, record: &Json) {
        let Some(payload) = record.get("payload") else {
            return;
        };
        let Some(id) = payload.get("approval_id").and_then(Json::as_str) else {
            return;
        };
        let Some(decision) = payload.get("decision") else {
            return;
        };
        let entry = self.meta.entry(id.to_string()).or_default();
        entry.reason = decision
            .get("reason_code")
            .and_then(Json::as_str)
            .map(str::to_string);
        entry.decision_id = decision
            .get("decision_id")
            .and_then(Json::as_str)
            .map(str::to_string);
        self.refresh(id);
    }

    fn observe_terminal(&mut self, record: &Json) {
        let Some(payload) = record.get("payload") else {
            return;
        };
        let Some(id) = payload.get("approval_id").and_then(Json::as_str) else {
            return;
        };
        let Some(state_text) = payload.get("state").and_then(Json::as_str) else {
            return;
        };
        let Some(state) = ApprovalState::parse(state_text) else {
            return;
        };
        if !matches!(state, ApprovalState::Expired | ApprovalState::Withdrawn) {
            return;
        }
        self.meta.entry(id.to_string()).or_default().terminal = Some(state);
        self.refresh(id);
    }

    fn observe_legacy_policy(&mut self, record: &Json) {
        if record.get("record_kind").and_then(Json::as_str) != Some("unmapped")
            || record.get("source").and_then(Json::as_str) != Some("hutch:policy")
        {
            return;
        }
        let Some(raw) = record.get("raw") else {
            return;
        };
        let Some(id) = raw.get("approval_id").and_then(Json::as_str) else {
            return;
        };
        let entry = self.meta.entry(id.to_string()).or_default();
        if let Some(decision) = raw.get("decision") {
            entry.reason = decision
                .get("reason_code")
                .and_then(Json::as_str)
                .map(str::to_string);
            entry.decision_id = decision
                .get("decision_id")
                .and_then(Json::as_str)
                .map(str::to_string);
        }
        if let Some(state) = raw.get("state").and_then(Json::as_str) {
            entry.state = Some(state.to_string());
        }
        self.refresh(id);
    }

    fn observe_run_started(&mut self, record: &Json) {
        let Some(run_id) = record.get("run_id").and_then(Json::as_str) else {
            return;
        };
        let Some(backend) = record
            .get("payload")
            .and_then(|payload| payload.get("backend"))
            .and_then(Json::as_str)
        else {
            return;
        };
        self.backends
            .insert(run_id.to_string(), backend.to_string());
        let ids = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.approval.run_id == run_id)
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        for id in ids {
            self.refresh(&id);
        }
    }

    fn observe_intent_flag(&mut self, record: &Json) {
        if record.get("record_kind").and_then(Json::as_str) != Some("unmapped")
            || record.get("source").and_then(Json::as_str) != Some("hutch:intent")
            || record.get("reason").and_then(Json::as_str) != Some("intent flag")
        {
            return;
        }
        let Some(raw) = record.get("raw") else {
            return;
        };
        let Some(approval_id) = raw.get("approval_id").and_then(Json::as_str) else {
            return;
        };
        let Some(reason) = raw.get("reason").and_then(Json::as_str) else {
            return;
        };
        self.flags
            .insert(approval_id.to_string(), reason.to_string());
        self.refresh(approval_id);
    }

    fn observe_disposed(&mut self, record: &Json) {
        if record.get("record_kind").and_then(Json::as_str) != Some("unmapped")
            || record.get("source").and_then(Json::as_str) != Some("hutch:proposals")
        {
            return;
        }
        let Some(raw) = record.get("raw") else {
            return;
        };
        if raw.get("event").and_then(Json::as_str) != Some("disposed") {
            return;
        }
        if let Some(approval_id) = raw.get("approval_id").and_then(Json::as_str) {
            self.disposed.insert(approval_id.to_string());
        }
    }

    fn observe_resolved(&mut self, record: &Json, kind: Option<&str>) {
        let id = record
            .get("payload")
            .and_then(|payload| payload.get("approval_id"))
            .and_then(Json::as_str)
            .or_else(|| {
                record
                    .get("raw")
                    .and_then(|raw| raw.get("approval_id"))
                    .and_then(Json::as_str)
            });
        let Some(id) = id else {
            return;
        };
        if matches!(
            kind,
            Some("approval.decided" | "approval.expired" | "approval.withdrawn")
        ) {
            self.resolved.insert(id.to_string());
            return;
        }
        let legacy = record.get("record_kind").and_then(Json::as_str) == Some("unmapped")
            && record.get("source").and_then(Json::as_str) == Some("hutch:policy")
            && record
                .get("raw")
                .and_then(|raw| raw.get("state"))
                .and_then(Json::as_str)
                .is_some();
        if legacy {
            self.resolved.insert(id.to_string());
        }
    }
}

fn requested_approval(record: &Json, payload: &Json, id: &str, flag: Option<String>) -> Approval {
    Approval {
        id: id.to_string(),
        run_id: record
            .get("run_id")
            .and_then(Json::as_str)
            .unwrap_or("unknown")
            .to_string(),
        session_id: string_option(record, "session_id"),
        state: ApprovalState::Pending,
        action_class: nested_text(payload, "action", "class"),
        action_tool: nested_text(payload, "action", "tool"),
        target_kind: nested_text(payload, "target", "kind"),
        target_value: nested_text(payload, "target", "value"),
        command: string_option(payload, "command"),
        summary: text(payload, "summary"),
        summary_truncated: payload
            .get("summary_truncated")
            .and_then(Json::as_bool)
            .unwrap_or(false),
        cost_so_far: bridge::money_from_json(payload.get("cost_so_far")),
        backend: "zeroclaw".to_string(),
        source_approval_id: text(payload, "source_approval_id"),
        correlated_tool_call_id: string_option(payload, "correlated_tool_call_id"),
        options: approval_options(payload),
        requested_at: park_time(record, payload),
        expires_at: text(payload, "expires_at"),
        decided_at: None,
        decided_by: None,
        decision: None,
        standing_rule_id: None,
        policy_reason: string_option(payload, "policy_reason"),
        decision_id: string_option(payload, "decision_id"),
        intent_flag: flag,
        kind: string_option(payload, "kind"),
        computer: payload
            .get("computer")
            .filter(|value| !matches!(value, Json::Null))
            .cloned(),
        run_seq: record.get("run_seq").and_then(Json::as_u32).unwrap_or(0),
        store_seq: record.get("store_seq").and_then(Json::as_u64).unwrap_or(0),
    }
}
