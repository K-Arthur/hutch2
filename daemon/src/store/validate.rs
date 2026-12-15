use crate::json::Json;

mod money;
mod shape;

use money::{validate_cost_record, validate_cost_summary, validate_money, validate_receipt};
use shape::{
    optional_nullable_string, require, require_bool, require_const, require_enum,
    require_enum_array, require_integer, require_nonempty, require_nullable_integer,
    require_nullable_number, require_nullable_string, require_object, require_string,
};

const EVENT_TYPES: &[&str] = &[
    "run.started",
    "tool.proposed",
    "approval.requested",
    "approval.decided",
    "tool.executed",
    "receipt.stored",
    "budget.tick",
    "run.ended",
    "run.interrupted",
    "policy.decision",
    "approval.expired",
    "approval.withdrawn",
];

pub fn validate_event(event: &Json) -> Result<(), String> {
    require_nonempty(event, "event_id", "envelope")?;
    require_schema_version(event, "envelope")?;
    require_integer(event, "store_seq", 1, "envelope")?;
    require_nonempty(event, "run_id", "envelope")?;
    require_integer(event, "run_seq", 1, "envelope")?;
    require_nullable_string(event, "session_id", "envelope")?;
    require_enum(event, "type", EVENT_TYPES, "envelope")?;
    require_string(event, "occurred_at", "envelope")?;
    require_string(event, "recorded_at", "envelope")?;
    validate_source(require(event, "source", "envelope")?)?;
    let payload = require(event, "payload", "envelope")?;
    require_object(payload, "payload")?;
    match event.get("type").and_then(Json::as_str) {
        Some("run.started") => validate_run_started(payload),
        Some("tool.proposed") => validate_tool_proposed(payload),
        Some("approval.requested") => validate_approval_requested(payload),
        Some("approval.decided") => validate_approval_decided(payload),
        Some("tool.executed") => validate_tool_executed(payload),
        Some("receipt.stored") => validate_receipt(require(payload, "receipt", "receipt.stored")?),
        Some("budget.tick") => validate_budget_tick(payload),
        Some("run.ended") => validate_run_ended(payload),
        Some("run.interrupted") => validate_run_interrupted(payload),
        Some("policy.decision") => validate_policy_decision(payload),
        Some("approval.expired") => validate_approval_terminal(payload, "expired"),
        Some("approval.withdrawn") => validate_approval_terminal(payload, "withdrawn"),
        _ => Err("event has no known type".to_string()),
    }
}

fn require_schema_version(record: &Json, context: &str) -> Result<(), String> {
    match record.get("schema_version").and_then(Json::as_str) {
        Some("1.0.0") | Some("1.1.0") => Ok(()),
        Some(_) => Err(format!("{context}: schema_version must be 1.0.0 or 1.1.0")),
        None => Err(format!("{context}: missing schema_version")),
    }
}

fn validate_source(source: &Json) -> Result<(), String> {
    require_object(source, "source")?;
    require_enum(
        source,
        "kind",
        &["acp", "zeroclaw_ledger", "hutch", "client", "provider"],
        "source",
    )?;
    require_nonempty(source, "ref", "source")?;
    require_nullable_integer(source, "seq", "source")?;
    match source.get("direction") {
        None | Some(Json::Null) => Ok(()),
        Some(Json::String(value)) if value == "in" || value == "out" => Ok(()),
        Some(_) => Err("source: direction must be in, out or null".to_string()),
    }
}

fn validate_run_started(payload: &Json) -> Result<(), String> {
    let context = "run.started";
    require_string(payload, "prompt", context)?;
    require_string(payload, "bot_id", context)?;
    require_string(payload, "backend", context)?;
    require_string(payload, "provider", context)?;
    require_string(payload, "model", context)?;
    let routing = require(payload, "routing", context)?;
    require_object(routing, "routing")?;
    let chain = require(routing, "fallback_chain", "routing")?;
    let items = chain
        .as_array()
        .ok_or_else(|| "routing: fallback_chain must be an array".to_string())?;
    for item in items {
        if item.as_str().is_none() {
            return Err("routing: fallback_chain items must be strings".to_string());
        }
    }
    require_integer(routing, "fallback_index", 0, "routing")?;
    require_nullable_string(routing, "variant", "routing")?;
    require_string(payload, "request_id", context)?;
    require_integer(payload, "turn", 1, context)?;
    Ok(())
}

fn validate_tool_proposed(payload: &Json) -> Result<(), String> {
    let context = "tool.proposed";
    require_string(payload, "tool_call_id", context)?;
    require_string(payload, "tool_name", context)?;
    require_object(require(payload, "raw_input", context)?, "raw_input")?;
    require_enum(
        payload,
        "status",
        &["pending", "running", "completed", "failed"],
        context,
    )?;
    require_nullable_string(payload, "approval_id", context)?;
    require_string(payload, "proposed_at", context)?;
    Ok(())
}

fn validate_approval_requested(payload: &Json) -> Result<(), String> {
    let context = "approval.requested";
    require_string(payload, "approval_id", context)?;
    require_string(payload, "source_approval_id", context)?;
    require_nullable_string(payload, "correlated_tool_call_id", context)?;
    let action = require(payload, "action", context)?;
    require_object(action, "action")?;
    require_string(action, "class", "action")?;
    require_string(action, "tool", "action")?;
    let target = require(payload, "target", context)?;
    require_object(target, "target")?;
    require_string(target, "kind", "target")?;
    require_string(target, "value", "target")?;
    require_nullable_string(payload, "command", context)?;
    require_string(payload, "summary", context)?;
    require_bool(payload, "summary_truncated", context)?;
    validate_money(require(payload, "cost_so_far", context)?, "cost_so_far")?;
    require_enum_array(
        payload,
        "options",
        &["approve_once", "approve_class", "deny"],
        context,
    )?;
    require_string(payload, "expires_at", context)?;
    optional_nullable_string(payload, "policy_reason", context)?;
    optional_nullable_string(payload, "decision_id", context)?;
    optional_nullable_string(payload, "requested_at", context)?;
    Ok(())
}

fn validate_run_interrupted(payload: &Json) -> Result<(), String> {
    let context = "run.interrupted";
    require_nonempty(payload, "detail", context)?;
    require_string(payload, "ended_at", context)?;
    Ok(())
}

fn validate_policy_decision(payload: &Json) -> Result<(), String> {
    let context = "policy.decision";
    let decision = require(payload, "decision", context)?;
    require_object(decision, "decision")?;
    require_nonempty(decision, "decision_id", "decision")?;
    require_nonempty(decision, "request_id", "decision")?;
    require_enum(decision, "decision", &["allow", "deny", "park"], "decision")?;
    require_nonempty(decision, "reason_code", "decision")?;
    require_string(decision, "explanation", "decision")?;
    require_string(decision, "decided_at", "decision")?;
    require_string(decision, "policy_version", "decision")?;
    require_object(
        require(decision, "matched_rule", "decision")?,
        "matched_rule",
    )?;
    require_nullable_string(payload, "approval_id", context)?;
    Ok(())
}

fn validate_approval_terminal(payload: &Json, state: &str) -> Result<(), String> {
    let context = if state == "expired" {
        "approval.expired"
    } else {
        "approval.withdrawn"
    };
    require_nonempty(payload, "approval_id", context)?;
    match payload.get("state").and_then(Json::as_str) {
        Some(actual) if actual == state => {}
        Some(_) => return Err(format!("{context}: state must be {state}")),
        None => return Err(format!("{context}: missing state")),
    }
    require_nonempty(payload, "reason", context)?;
    Ok(())
}

fn validate_approval_decided(payload: &Json) -> Result<(), String> {
    let context = "approval.decided";
    require_string(payload, "approval_id", context)?;
    require_enum(
        payload,
        "decision",
        &["approve_once", "approve_class", "deny"],
        context,
    )?;
    require_string(payload, "option_id", context)?;
    require_string(payload, "decided_by", context)?;
    require_string(payload, "decided_at", context)?;
    require_nullable_string(payload, "standing_rule_id", context)?;
    Ok(())
}

fn validate_tool_executed(payload: &Json) -> Result<(), String> {
    let context = "tool.executed";
    require_string(payload, "tool_call_id", context)?;
    require_string(payload, "tool_name", context)?;
    require_enum(payload, "status", &["completed", "failed"], context)?;
    require_string(payload, "started_at", context)?;
    require_string(payload, "ended_at", context)?;
    let result = require(payload, "result", context)?;
    require_object(result, "result")?;
    require_nullable_string(result, "output", "result")?;
    require_bool(result, "truncated", "result")?;
    validate_receipt(require(payload, "receipt", context)?)
}

fn validate_budget_tick(payload: &Json) -> Result<(), String> {
    let context = "budget.tick";
    validate_cost_record(require(payload, "cost", context)?)?;
    require_nullable_number(payload, "run_total_usd", context)?;
    require_nullable_number(payload, "session_total_usd", context)?;
    Ok(())
}

fn validate_run_ended(payload: &Json) -> Result<(), String> {
    let context = "run.ended";
    require_enum(
        payload,
        "stop_reason",
        &[
            "end_turn",
            "cancelled",
            "error",
            "timeout",
            "budget_exhausted",
            "policy_denied",
        ],
        context,
    )?;
    require_string(payload, "content", context)?;
    require_integer(payload, "chunk_count", 0, context)?;
    require_bool(payload, "content_matches", context)?;
    require_string(payload, "ended_at", context)?;
    validate_cost_summary(require(payload, "cost_summary", context)?)?;
    if payload.get("terminal").and_then(Json::as_bool) != Some(true) {
        return Err("run.ended: terminal must be true".to_string());
    }
    Ok(())
}

pub fn validate_unmapped(record: &Json) -> Result<(), String> {
    let context = "unmapped";
    require_schema_version(record, context)?;
    require_integer(record, "store_seq", 1, context)?;
    require_nonempty(record, "run_id", context)?;
    require_integer(record, "run_seq", 1, context)?;
    require_const(record, "record_kind", "unmapped", context)?;
    require_nonempty(record, "source", context)?;
    require_nonempty(record, "reason", context)?;
    require_object(require(record, "raw", context)?, "raw")?;
    if record.get("mapped").and_then(Json::as_bool) != Some(false) {
        return Err("unmapped: mapped must be false".to_string());
    }
    require_string(record, "recorded_at", context)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::payload;

    fn event(event_type: crate::store::EventType, payload: Json) -> Json {
        Json::object(vec![
            ("event_id", Json::string("evt-1")),
            ("schema_version", Json::string("1.0.0")),
            ("store_seq", Json::from(1)),
            ("run_id", Json::string("run-1")),
            ("run_seq", Json::from(1)),
            ("session_id", Json::string("session-1")),
            ("type", Json::string(event_type.as_str())),
            ("occurred_at", Json::string("2026-12-11T00:00:00Z")),
            ("recorded_at", Json::string("2026-12-11T00:00:00Z")),
            (
                "source",
                Json::object(vec![
                    ("kind", Json::string("hutch")),
                    ("ref", Json::string("test")),
                    ("seq", Json::Null),
                    ("direction", Json::Null),
                ]),
            ),
            ("payload", payload),
        ])
    }

    #[test]
    fn accepts_a_valid_run_started() {
        let payload = payload::run_started(&payload::RunStarted {
            prompt: "hello".to_string(),
            bot_id: "default".to_string(),
            backend: "zeroclaw".to_string(),
            provider: "provider".to_string(),
            model: "model".to_string(),
            routing_chain: vec![],
            routing_index: 0,
            routing_variant: None,
            request_id: "req-1".to_string(),
            turn: 1,
        });
        validate_event(&event(crate::store::EventType::RunStarted, payload)).expect("valid");
    }

    #[test]
    fn rejects_an_unknown_event_type_and_missing_fields() {
        let payload = payload::run_started(&payload::RunStarted {
            prompt: "hello".to_string(),
            bot_id: "default".to_string(),
            backend: "zeroclaw".to_string(),
            provider: "provider".to_string(),
            model: "model".to_string(),
            routing_chain: vec![],
            routing_index: 0,
            routing_variant: None,
            request_id: "req-1".to_string(),
            turn: 1,
        });
        let mut valid_event = event(crate::store::EventType::RunStarted, payload);
        if let Json::Object(entries) = &mut valid_event
            && let Some((_, value)) = entries.iter_mut().find(|(key, _)| key == "type")
        {
            *value = Json::string("run.paused");
        }
        assert!(validate_event(&valid_event).is_err());
        let mut empty = event(crate::store::EventType::RunStarted, Json::object(vec![]));
        if let Json::Object(entries) = &mut empty
            && let Some((_, value)) = entries.iter_mut().find(|(key, _)| key == "type")
        {
            *value = Json::string("run.started");
        }
        assert!(validate_event(&empty).is_err());
    }

    #[test]
    fn rejects_unpriced_cost_with_a_zero() {
        let cost = Json::object(vec![
            ("cost_id", Json::string("cost-1")),
            ("basis", Json::string("hutch_computed")),
            ("generation_id", Json::Null),
            ("serving_endpoint", Json::Null),
            ("model", Json::string("model")),
            ("provider", Json::string("provider")),
            ("input_tokens", Json::from(1)),
            ("output_tokens", Json::from(1)),
            ("cached_input_tokens", Json::from(0)),
            ("total_tokens", Json::from(2)),
            ("priced_tokens", Json::from(0)),
            ("unpriced_tokens", Json::from(2)),
            ("pricing_available", Json::from(false)),
            ("unit_prices", Json::Null),
            ("computed_usd", Json::from(0.0)),
            ("provider_cost_usd", Json::Null),
            ("reconciliation", Json::string("unavailable")),
        ]);
        assert!(validate_cost_record(&cost).is_err());
    }
}
