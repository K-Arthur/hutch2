use crate::json::Json;

mod computer;
mod money;
mod routing;
mod shape;
mod standing;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_v1_4;
mod v1_3;
mod v1_4;
mod v1_5;
mod v1_6;
mod v1_7;
mod v1_8;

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
    "standing_rule",
    "routing.decision",
    "routing.fallback",
    "routing.fallback_served",
    "cache.measurement",
    "context.condense",
    "pairing",
    "diff.artifact",
    "persistent.step",
    "verification.check",
    "delegation.started",
    "delegation.ended",
];

pub fn validate_event(event: &Json) -> Result<(), String> {
    require_nonempty(event, "event_id", "envelope")?;
    require_schema_version(event, "envelope")?;
    require_integer(event, "store_seq", 1, "envelope")?;
    let event_type = event
        .get("type")
        .and_then(Json::as_str)
        .ok_or_else(|| "envelope: type must be a string".to_string())?;
    if !v1_6::is_type(event_type) && !v1_8::is_bot_type(event_type) {
        require_enum(event, "type", EVENT_TYPES, "envelope")?;
    }
    validate_event_scope(event, event_type)?;
    require_string(event, "occurred_at", "envelope")?;
    require_string(event, "recorded_at", "envelope")?;
    validate_source(require(event, "source", "envelope")?)?;
    let payload = require(event, "payload", "envelope")?;
    require_object(payload, "payload")?;
    match event_type {
        "run.started" => validate_run_started(payload),
        "tool.proposed" => validate_tool_proposed(payload),
        "approval.requested" => validate_approval_requested(payload),
        "approval.decided" => validate_approval_decided(payload),
        "tool.executed" => validate_tool_executed(payload),
        "receipt.stored" => validate_receipt(require(payload, "receipt", "receipt.stored")?),
        "budget.tick" => validate_budget_tick(payload),
        "run.ended" => validate_run_ended(payload),
        "run.interrupted" => validate_run_interrupted(payload),
        "policy.decision" => validate_policy_decision(payload),
        "approval.expired" => validate_approval_terminal(payload, "expired"),
        "approval.withdrawn" => validate_approval_terminal(payload, "withdrawn"),
        "standing_rule" => standing::validate(payload, event.get("run_id").is_some()),
        "routing.decision" => routing::validate_decision(payload),
        "routing.fallback" => routing::validate_fallback(payload),
        "routing.fallback_served" => routing::validate_fallback_served(payload),
        "cache.measurement" => routing::validate_cache_measurement(payload),
        "context.condense" => v1_3::validate_context_condense(payload),
        "pairing" => v1_3::validate_pairing(payload),
        "diff.artifact" => v1_4::validate_diff_artifact(payload),
        "persistent.step" => v1_5::validate_persistent_step(payload),
        "verification.check" => v1_5::validate_verification_check(payload),
        "delegation.started" | "delegation.ended" => v1_7::validate_delegation(event_type, payload),
        other if v1_8::is_bot_type(other) => v1_8::validate_bot(other, payload),
        other if v1_6::is_type(other) => v1_6::validate(other, payload),
        _ => Err("event has no known type".to_string()),
    }
}

fn validate_event_scope(event: &Json, event_type: &str) -> Result<(), String> {
    if event_type == "pairing" {
        return validate_pairing_scope(event);
    }
    if v1_6::is_type(event_type) || v1_8::is_bot_type(event_type) {
        return v1_6::validate_scope(event, event_type);
    }
    if event_type == "standing_rule" {
        let has_run = event.get("run_id").is_some();
        let has_seq = event.get("run_seq").is_some();
        if has_run != has_seq {
            return Err("standing_rule: run_id and run_seq must appear together".to_string());
        }
        if has_run {
            require_nonempty(event, "run_id", "standing_rule")?;
            require_integer(event, "run_seq", 1, "standing_rule")?;
        }
        if let Some(session) = event.get("session_id")
            && !matches!(session, Json::String(_) | Json::Null)
        {
            return Err("standing_rule: session_id must be a string or null".to_string());
        }
        return Ok(());
    }
    require_nonempty(event, "run_id", "envelope")?;
    require_integer(event, "run_seq", 1, "envelope")?;
    require_nullable_string(event, "session_id", "envelope")?;
    Ok(())
}

fn validate_pairing_scope(event: &Json) -> Result<(), String> {
    if event.get("run_id").is_some() || event.get("run_seq").is_some() {
        return Err("pairing: run_id and run_seq are not used".to_string());
    }
    if let Some(session) = event.get("session_id")
        && !matches!(session, Json::String(_) | Json::Null)
    {
        return Err("pairing: session_id must be a string or null".to_string());
    }
    Ok(())
}

fn require_schema_version(record: &Json, context: &str) -> Result<(), String> {
    let version = record
        .get("schema_version")
        .and_then(Json::as_str)
        .ok_or_else(|| format!("{context}: missing schema_version"))?;
    let supported = version == crate::versions::C3_SCHEMA_VERSION
        || crate::versions::C3_LEGACY_SCHEMA_VERSIONS.contains(&version);
    if supported {
        return Ok(());
    }
    let mut allowed = crate::versions::C3_LEGACY_SCHEMA_VERSIONS.to_vec();
    allowed.push(crate::versions::C3_SCHEMA_VERSION);
    Err(format!(
        "{context}: schema_version must be one of {}",
        allowed.join(", ")
    ))
}

fn validate_source(source: &Json) -> Result<(), String> {
    require_object(source, "source")?;
    require_enum(
        source,
        "kind",
        &["acp", "hutch", "client", "provider"],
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
    v1_4::validate_run_started_extras(payload)?;
    v1_5::validate_run_started_extras(payload)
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
    if let Some(source) = payload.get("args_source") {
        match source.as_str() {
            Some("tool_call" | "tool_call_update" | "tool_call+tool_call_update") => {}
            Some(_) => return Err("tool.proposed: args_source has an unknown value".to_string()),
            None => return Err("tool.proposed: args_source must be a string".to_string()),
        }
    }
    if let Some(seq) = payload.get("args_source_seq")
        && !matches!(seq, Json::Int(_) | Json::Null)
    {
        return Err("tool.proposed: args_source_seq must be an integer or null".to_string());
    }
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
        &["approve_once", "approve_class", "allow_run", "deny"],
        context,
    )?;
    require_string(payload, "expires_at", context)?;
    optional_nullable_string(payload, "policy_reason", context)?;
    optional_nullable_string(payload, "decision_id", context)?;
    optional_nullable_string(payload, "requested_at", context)?;
    computer::validate_approval_computer(payload, context)?;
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
        &["approve_once", "approve_class", "allow_run", "deny"],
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
    v1_5::validate_run_ended_extras(payload)
}

pub fn validate_unmapped(record: &Json) -> Result<(), String> {
    let context = "unmapped";
    require_schema_version(record, context)?;
    require_integer(record, "store_seq", 1, context)?;
    let has_run = record.get("run_id").is_some();
    let has_session = record.get("session_id").is_some();
    if has_run {
        require_nonempty(record, "run_id", context)?;
        require_integer(record, "run_seq", 1, context)?;
    } else if has_session {
        require_nonempty(record, "session_id", context)?;
        if record.get("run_seq").is_some() {
            return Err("unmapped: run_seq requires run_id".to_string());
        }
    } else {
        return Err("unmapped: record needs run_id or session_id".to_string());
    }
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
