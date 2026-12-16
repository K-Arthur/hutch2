use std::collections::HashMap;

use hutch_policy::is_expired;

use crate::json::Json;

use super::bridge;
use super::queue::{Approval, ApprovalState};

struct DecisionRecord {
    decision: String,
    decided_at: Option<String>,
    standing_rule_id: Option<String>,
    decided_by: Option<String>,
}

#[derive(Default)]
struct PolicyMeta {
    reason: Option<String>,
    decision_id: Option<String>,
    state: Option<String>,
    terminal: Option<ApprovalState>,
}

pub fn project_approvals(records: &[Json], now: &str) -> Vec<Approval> {
    let backends = run_backends(records);
    let decisions = decisions(records);
    let meta = policy_meta(records);
    let flags = intent_flags(records);
    records
        .iter()
        .filter_map(|record| project_one(record, &decisions, &meta, &backends, &flags, now))
        .collect()
}

type Decisions = HashMap<String, DecisionRecord>;
type Meta = HashMap<String, PolicyMeta>;
type Backends = HashMap<String, String>;
type Flags = HashMap<String, String>;

fn project_one(
    record: &Json,
    decisions: &Decisions,
    meta: &Meta,
    backends: &Backends,
    flags: &Flags,
    now: &str,
) -> Option<Approval> {
    if record.get("type").and_then(Json::as_str) != Some("approval.requested") {
        return None;
    }
    let payload = record.get("payload")?;
    let id = payload.get("approval_id").and_then(Json::as_str)?;
    let run_id = record
        .get("run_id")
        .and_then(Json::as_str)
        .unwrap_or("unknown");
    let decision = decisions.get(id);
    let policy = meta.get(id);
    let expires_at = text(payload, "expires_at");
    Some(Approval {
        id: id.to_string(),
        run_id: run_id.to_string(),
        session_id: string_option(record, "session_id"),
        state: approval_state(decision, policy, &expires_at, now),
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
        backend: backends
            .get(run_id)
            .cloned()
            .unwrap_or_else(|| "zeroclaw".to_string()),
        source_approval_id: text(payload, "source_approval_id"),
        correlated_tool_call_id: string_option(payload, "correlated_tool_call_id"),
        options: approval_options(payload),
        requested_at: park_time(record, payload),
        expires_at,
        decided_at: decision.and_then(|decision| decision.decided_at.clone()),
        decided_by: decision.and_then(|decision| decision.decided_by.clone()),
        decision: decision.map(|decision| decision.decision.clone()),
        standing_rule_id: decision.and_then(|decision| decision.standing_rule_id.clone()),
        policy_reason: string_option(payload, "policy_reason")
            .or_else(|| policy.and_then(|meta| meta.reason.clone())),
        decision_id: string_option(payload, "decision_id")
            .or_else(|| policy.and_then(|meta| meta.decision_id.clone())),
        intent_flag: flags.get(id).cloned(),
        run_seq: record.get("run_seq").and_then(Json::as_u32).unwrap_or(0),
        store_seq: record.get("store_seq").and_then(Json::as_u64).unwrap_or(0),
    })
}

fn approval_state(
    decision: Option<&DecisionRecord>,
    policy: Option<&PolicyMeta>,
    expires_at: &str,
    now: &str,
) -> ApprovalState {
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
        _ if is_expired(expires_at, now) => ApprovalState::Expired,
        _ => ApprovalState::Pending,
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

fn decisions(records: &[Json]) -> HashMap<String, DecisionRecord> {
    let mut map = HashMap::new();
    for record in records {
        if record.get("type").and_then(Json::as_str) != Some("approval.decided") {
            continue;
        }
        let Some(payload) = record.get("payload") else {
            continue;
        };
        let id = text(payload, "approval_id");
        map.insert(
            id,
            DecisionRecord {
                decision: text(payload, "decision"),
                decided_at: payload
                    .get("decided_at")
                    .and_then(Json::as_str)
                    .map(str::to_string),
                standing_rule_id: payload
                    .get("standing_rule_id")
                    .and_then(Json::as_str)
                    .map(str::to_string),
                decided_by: payload
                    .get("decided_by")
                    .and_then(Json::as_str)
                    .map(str::to_string),
            },
        );
    }
    map
}

fn policy_meta(records: &[Json]) -> HashMap<String, PolicyMeta> {
    let mut map = HashMap::new();
    for record in records {
        match record.get("type").and_then(Json::as_str) {
            Some("policy.decision") => policy_decision_meta(record, &mut map),
            Some("approval.expired") | Some("approval.withdrawn") => {
                terminal_meta(record, &mut map)
            }
            _ => legacy_policy_meta(record, &mut map),
        }
    }
    map
}

fn policy_decision_meta(record: &Json, map: &mut HashMap<String, PolicyMeta>) {
    let Some(payload) = record.get("payload") else {
        return;
    };
    let Some(id) = payload.get("approval_id").and_then(Json::as_str) else {
        return;
    };
    let Some(decision) = payload.get("decision") else {
        return;
    };
    let entry = map.entry(id.to_string()).or_default();
    entry.reason = decision
        .get("reason_code")
        .and_then(Json::as_str)
        .map(str::to_string);
    entry.decision_id = decision
        .get("decision_id")
        .and_then(Json::as_str)
        .map(str::to_string);
}

fn terminal_meta(record: &Json, map: &mut HashMap<String, PolicyMeta>) {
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
    map.entry(id.to_string()).or_default().terminal = Some(state);
}

fn legacy_policy_meta(record: &Json, map: &mut HashMap<String, PolicyMeta>) {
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
    let entry = map.entry(id.to_string()).or_default();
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
}

fn run_backends(records: &[Json]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for record in records {
        if record.get("type").and_then(Json::as_str) != Some("run.started") {
            continue;
        }
        let Some(run_id) = record.get("run_id").and_then(Json::as_str) else {
            continue;
        };
        if let Some(backend) = record
            .get("payload")
            .and_then(|payload| payload.get("backend"))
            .and_then(Json::as_str)
        {
            map.insert(run_id.to_string(), backend.to_string());
        }
    }
    map
}

fn intent_flags(records: &[Json]) -> Flags {
    let mut map = HashMap::new();
    for record in records {
        if record.get("record_kind").and_then(Json::as_str) != Some("unmapped")
            || record.get("source").and_then(Json::as_str) != Some("hutch:intent")
            || record.get("reason").and_then(Json::as_str) != Some("intent flag")
        {
            continue;
        }
        let Some(raw) = record.get("raw") else {
            continue;
        };
        let Some(approval_id) = raw.get("approval_id").and_then(Json::as_str) else {
            continue;
        };
        if let Some(reason) = raw.get("reason").and_then(Json::as_str) {
            map.insert(approval_id.to_string(), reason.to_string());
        }
    }
    map
}

fn text(value: &Json, key: &str) -> String {
    value
        .get(key)
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_string()
}
