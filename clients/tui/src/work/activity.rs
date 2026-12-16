use std::collections::{BTreeMap, HashSet};

use serde_json::Value;

use crate::model::RunDetail;
use crate::work::approval::ApprovalView;
use crate::work::receipts::TraceRef;
use crate::work::rules::StandingRule;
use crate::work::time::now_secs;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityTone {
    Info,
    Good,
    Warn,
    Bad,
    Neutral,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityEntry {
    pub at: String,
    pub kind: String,
    pub text: String,
    pub trace: String,
    pub run_id: Option<String>,
    pub tone: ActivityTone,
}

pub fn activity_entries(
    details: &BTreeMap<String, RunDetail>,
    approvals: &[ApprovalView],
    rules: &[StandingRule],
) -> Vec<ActivityEntry> {
    let mut entries = Vec::new();
    let mut seen_approvals = HashSet::new();
    let mut seen_rules = HashSet::new();
    for detail in details.values() {
        collect_detail_activity(detail, &mut entries, &mut seen_approvals, &mut seen_rules);
    }
    collect_approval_fallback(approvals, &seen_approvals, &mut entries);
    collect_rule_fallback(rules, &seen_rules, &mut entries);
    entries.sort_by(|left, right| right.at.cmp(&left.at));
    entries
}

fn collect_detail_activity(
    detail: &RunDetail,
    entries: &mut Vec<ActivityEntry>,
    seen_approvals: &mut HashSet<String>,
    seen_rules: &mut HashSet<(String, String)>,
) {
    for event in &detail.events {
        let kind = event.get("type").and_then(Value::as_str).unwrap_or("");
        let at = event
            .get("occurred_at")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let trace = TraceRef::from_event(event).label();
        let payload = event.get("payload").unwrap_or(&Value::Null);
        if let Some(entry) = detail_entry(
            detail,
            kind,
            &at,
            trace,
            payload,
            seen_approvals,
            seen_rules,
        ) {
            entries.push(entry);
        }
    }
}

fn entry(
    kind: &str,
    at: &str,
    trace: &str,
    run_id: &str,
    text: String,
    tone: ActivityTone,
) -> ActivityEntry {
    ActivityEntry {
        at: at.to_string(),
        kind: kind.to_string(),
        text,
        trace: trace.to_string(),
        run_id: Some(run_id.to_string()),
        tone,
    }
}

fn detail_entry(
    detail: &RunDetail,
    kind: &str,
    at: &str,
    trace: String,
    payload: &Value,
    seen_approvals: &mut HashSet<String>,
    seen_rules: &mut HashSet<(String, String)>,
) -> Option<ActivityEntry> {
    let run_id = detail.run.id.clone();
    match kind {
        "run.started" => Some(entry(
            kind,
            at,
            &trace,
            &run_id,
            format!(
                "run started · {} · {}",
                short_runtime_id(&run_id),
                truncate(&text_at(payload, "prompt"), 64)
            ),
            ActivityTone::Info,
        )),
        "approval.requested" | "approval.decided" | "approval.expired" | "approval.withdrawn" => {
            approval_entry(kind, at, &trace, &run_id, payload, seen_approvals)
        }
        "tool.executed" | "receipt.stored" => Some(tool_entry(kind, at, &trace, &run_id, payload)),
        "standing_rule" => rule_event(payload, at, trace, run_id, seen_rules),
        "run.ended" => Some(entry(
            kind,
            at,
            &trace,
            &run_id,
            format!(
                "run ended · {} · stop_reason {}",
                detail.run.state,
                text_at(payload, "stop_reason")
            ),
            if detail.run.state == "completed" {
                ActivityTone::Good
            } else {
                ActivityTone::Bad
            },
        )),
        _ => None,
    }
}

fn approval_entry(
    kind: &str,
    at: &str,
    trace: &str,
    run_id: &str,
    payload: &Value,
    seen: &mut HashSet<String>,
) -> Option<ActivityEntry> {
    mark_approval(payload, seen);
    let (text, tone) = match kind {
        "approval.requested" => (
            format!(
                "approval requested · {} {} · {}",
                text_pointer(payload, "/action/class"),
                text_pointer(payload, "/action/tool"),
                truncate(&text_pointer(payload, "/target/value"), 56)
            ),
            ActivityTone::Warn,
        ),
        "approval.decided" => (
            format!(
                "approval decided · {} · {} · by {}",
                text_at(payload, "decision"),
                text_at(payload, "approval_id"),
                text_at(payload, "decided_by")
            ),
            if text_at(payload, "decision") == "deny" {
                ActivityTone::Neutral
            } else {
                ActivityTone::Good
            },
        ),
        _ => (
            format!(
                "approval {} · {}",
                kind.trim_start_matches("approval."),
                text_at(payload, "reason")
            ),
            ActivityTone::Neutral,
        ),
    };
    Some(entry(kind, at, trace, run_id, text, tone))
}

fn tool_entry(kind: &str, at: &str, trace: &str, run_id: &str, payload: &Value) -> ActivityEntry {
    let receipt = payload.get("receipt");
    let receipt_id = receipt
        .and_then(|item| item.get("receipt_id"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let outcome = receipt
        .and_then(|item| item.get("outcome"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let text = if kind == "receipt.stored" {
        format!("denial receipt · {receipt_id} · {outcome}")
    } else {
        format!(
            "tool executed · {} · {outcome} · receipt {receipt_id}",
            text_at(payload, "tool_name")
        )
    };
    let tone = if outcome == "failed" {
        ActivityTone::Bad
    } else if kind == "receipt.stored" {
        ActivityTone::Neutral
    } else {
        ActivityTone::Good
    };
    entry(kind, at, trace, run_id, text, tone)
}

fn mark_approval(payload: &Value, seen: &mut HashSet<String>) {
    if let Some(id) = payload.get("approval_id").and_then(Value::as_str) {
        seen.insert(id.to_string());
    }
}

fn rule_event(
    payload: &Value,
    at: &str,
    trace: String,
    run_id: String,
    seen: &mut HashSet<(String, String)>,
) -> Option<ActivityEntry> {
    let event = text_at(payload, "event");
    let rule_id = text_at(payload, "rule_id");
    seen.insert((rule_id.clone(), event.clone()));
    let delta = payload
        .get("uses_delta")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let detail = if delta > 0 {
        format!("uses +{delta}")
    } else {
        payload
            .get("reason_code")
            .or_else(|| payload.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let text = if detail.is_empty() {
        format!("standing rule {event} · {rule_id}")
    } else {
        format!("standing rule {event} · {rule_id} · {detail}")
    };
    Some(ActivityEntry {
        at: at.to_string(),
        kind: "standing_rule".to_string(),
        text,
        trace,
        run_id: Some(run_id),
        tone: rule_tone(&event),
    })
}

fn rule_tone(event: &str) -> ActivityTone {
    match event {
        "created" | "used" => ActivityTone::Good,
        "refused" => ActivityTone::Warn,
        "revoked" | "edited" => ActivityTone::Neutral,
        _ => ActivityTone::Info,
    }
}

fn collect_approval_fallback(
    approvals: &[ApprovalView],
    seen: &HashSet<String>,
    entries: &mut Vec<ActivityEntry>,
) {
    for approval in approvals {
        if seen.contains(&approval.id) {
            continue;
        }
        let text = format!(
            "approval {} · {} {} · {}",
            approval.state_word(now_secs()),
            approval.action.class,
            approval.action.tool,
            truncate(&approval.target.value, 56)
        );
        entries.push(ActivityEntry {
            at: approval
                .decided_at
                .clone()
                .unwrap_or_else(|| approval.requested_at.clone()),
            kind: "approval".to_string(),
            text,
            trace: format!("approval {} · run {}", approval.id, approval.run_id),
            run_id: Some(approval.run_id.clone()),
            tone: if approval.state == "denied" {
                ActivityTone::Neutral
            } else {
                ActivityTone::Warn
            },
        });
    }
}

fn collect_rule_fallback(
    rules: &[StandingRule],
    seen: &HashSet<(String, String)>,
    entries: &mut Vec<ActivityEntry>,
) {
    for rule in rules {
        if !seen.contains(&(rule.id.clone(), "created".to_string())) {
            entries.push(rule_snapshot_entry(
                &rule.created_at,
                format!(
                    "standing rule created · {} · {}",
                    rule.id,
                    rule.scope_label()
                ),
                ActivityTone::Good,
                &rule.id,
            ));
        }
        if rule.revoked_at.is_some() && !seen.contains(&(rule.id.clone(), "revoked".to_string())) {
            entries.push(rule_snapshot_entry(
                rule.revoked_at.as_deref().unwrap_or(&rule.updated_at),
                format!(
                    "standing rule revoked · {} · {}",
                    rule.id,
                    rule.scope_label()
                ),
                ActivityTone::Neutral,
                &rule.id,
            ));
        }
    }
}

fn rule_snapshot_entry(at: &str, text: String, tone: ActivityTone, id: &str) -> ActivityEntry {
    ActivityEntry {
        at: at.to_string(),
        kind: "standing_rule".to_string(),
        text,
        trace: format!("standing rule {id} · store snapshot"),
        run_id: None,
        tone,
    }
}

fn text_at(payload: &Value, key: &str) -> String {
    payload
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn text_pointer(payload: &Value, pointer: &str) -> String {
    payload
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn short_runtime_id(id: &str) -> String {
    id.rsplit_once('-')
        .map(|(_, tail)| tail.to_string())
        .filter(|tail| !tail.is_empty())
        .unwrap_or_else(|| id.chars().take(12).collect())
}

fn truncate(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut out: String = text.chars().take(limit.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests;
