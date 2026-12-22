use crate::json::Json;

use super::shape::{
    optional_nullable_number, optional_nullable_string, require, require_bool, require_const,
    require_enum, require_integer, require_object, require_string,
};

pub(super) fn validate_run_started_extras(payload: &Json) -> Result<(), String> {
    let context = "run.started";
    if let Some(cap) = payload.get("run_cap_usd") {
        match cap {
            Json::Null => {}
            Json::Int(value) if *value >= 0 => {}
            Json::Float(value) if value.is_finite() && *value >= 0.0 => {}
            _ => {
                return Err(format!(
                    "{context}: run_cap_usd must be non-negative or null"
                ));
            }
        }
    }
    match payload.get("origin") {
        None | Some(Json::Null) => Ok(()),
        Some(value) => validate_client_origin(value, context),
    }
}

fn validate_client_origin(value: &Json, context: &str) -> Result<(), String> {
    require_object(value, "origin")?;
    require_enum(value, "platform", &["desktop", "phone"], "origin")
        .map_err(|_| format!("{context}: origin.platform must be desktop or phone"))
}

pub(super) fn validate_diff_artifact(payload: &Json) -> Result<(), String> {
    require_object(payload, "diff.artifact")?;
    if payload.get("artifact_kind").and_then(Json::as_str) == Some("coding_checks") {
        return validate_coding_checks(payload);
    }
    if payload.get("binding_kind").is_some() {
        return require_string(payload, "binding_kind", "diff.artifact");
    }
    require_enum(
        payload,
        "artifact_kind",
        &[
            "coding_diff",
            "coding_diff_resolution",
            "coding_diff_discarded",
        ],
        "diff.artifact",
    )
}

fn validate_coding_checks(payload: &Json) -> Result<(), String> {
    let context = "diff.artifact.coding_checks";
    require_const(payload, "artifact_kind", "coding_checks", context)?;
    require_bool(payload, "configured", context)?;
    require_bool(payload, "passed", context)?;
    validate_statement(payload, context)?;
    require_string(payload, "recorded_at", context)?;
    if payload.get("error").is_some() {
        return validate_coding_checks_error(payload, context);
    }
    require_integer(payload, "max_fix_attempts", 0, context)?;
    validate_fix_attempts(payload, context)?;
    validate_check_results(require(payload, "checks", context)?, "checks")?;
    validate_self_review(require(payload, "self_review", context)?)
}

fn validate_statement(payload: &Json, context: &str) -> Result<(), String> {
    match payload.get("statement") {
        Some(Json::String(_)) | Some(Json::Null) => Ok(()),
        _ => Err(format!("{context}: statement must be a string or null")),
    }
}

fn validate_coding_checks_error(payload: &Json, context: &str) -> Result<(), String> {
    require_string(payload, "error", context)?;
    if !require_bool(payload, "configured", context)? {
        return Err(format!("{context}: a config error record is configured"));
    }
    if require_bool(payload, "passed", context)? {
        return Err(format!("{context}: a config error record has not passed"));
    }
    Ok(())
}

fn validate_fix_attempts(payload: &Json, context: &str) -> Result<(), String> {
    let items = require(payload, "fix_attempts", context)?
        .as_array()
        .ok_or_else(|| format!("{context}: fix_attempts must be an array"))?;
    for item in items {
        require_object(item, "fix_attempts item")?;
        require_integer(item, "attempt", 1, "fix_attempts item")?;
        require_enum(
            item,
            "reason",
            &["checks_failed", "self_review_failed"],
            "fix_attempts item",
        )?;
        require_string(item, "feedback", "fix_attempts item")?;
        require_string(item, "agent_response", "fix_attempts item")?;
    }
    Ok(())
}

fn validate_check_results(value: &Json, name: &str) -> Result<(), String> {
    let context = format!("diff.artifact {name}");
    let items = value
        .as_array()
        .ok_or_else(|| format!("{context} must be an array"))?;
    for item in items {
        validate_check_result(item, &context)?;
    }
    Ok(())
}

fn validate_check_result(item: &Json, context: &str) -> Result<(), String> {
    require_object(item, context)?;
    require_enum(item, "kind", &["lint", "test"], context)?;
    let command = require(item, "command", context)?
        .as_array()
        .ok_or_else(|| format!("{context}: command must be an array"))?;
    if command.is_empty() {
        return Err(format!("{context}: command must not be empty"));
    }
    for part in command {
        if part.as_str().is_none() {
            return Err(format!("{context}: command items must be strings"));
        }
    }
    match item.get("exit_code") {
        Some(Json::Null) | Some(Json::Int(_)) => {}
        _ => return Err(format!("{context}: exit_code must be an integer or null")),
    }
    require_bool(item, "passed", context)?;
    require_string(item, "output_tail", context)
}

fn validate_self_review(review: &Json) -> Result<(), String> {
    let context = "diff.artifact self_review";
    require_object(review, context)?;
    let prompted = require_bool(review, "agent_prompted", context)?;
    if !prompted {
        require_string(review, "skipped_reason", context)?;
        return Ok(());
    }
    require_string(review, "agent_response", context)?;
    require_bool(review, "agent_passed", context)?;
    require_bool(review, "passed", context)?;
    let facts = require(review, "deterministic", context)?;
    validate_review_facts(facts)
}

fn validate_review_facts(facts: &Json) -> Result<(), String> {
    let context = "diff.artifact self_review deterministic";
    require_object(facts, context)?;
    require_bool(facts, "test_files_unchanged", context)?;
    for key in ["changed_test_files", "created_files", "scratch_files"] {
        let items = require(facts, key, context)?
            .as_array()
            .ok_or_else(|| format!("{context}: {key} must be an array"))?;
        if items.iter().any(|item| item.as_str().is_none()) {
            return Err(format!("{context}: {key} items must be strings"));
        }
    }
    validate_check_results(
        require(facts, "reproduction_rerun", context)?,
        "reproduction_rerun",
    )
}

pub(super) fn validate_cache_write_fields(payload: &Json) -> Result<(), String> {
    let context = "cache.measurement";
    optional_nullable_string(payload, "cost_id", context)?;
    match payload.get("cache_write_state") {
        None | Some(Json::Null) => {}
        Some(Json::String(value)) if value == "measured" || value == "unavailable" => {}
        Some(_) => return Err(format!("{context}: cache_write_state has unknown value")),
    }
    optional_nullable_integer(payload, "cache_write_tokens", context)?;
    optional_nullable_string(payload, "cache_write_field", context)?;
    optional_nullable_number(payload, "cache_write_rate_per_token", context)?;
    optional_nullable_string(payload, "cache_write_rate_source", context)?;
    optional_nullable_integer(payload, "unpriced_cache_write_tokens", context)?;
    optional_nullable_number(payload, "cache_write_cost_usd", context)
}

fn optional_nullable_integer(payload: &Json, key: &str, context: &str) -> Result<(), String> {
    match payload.get(key) {
        None | Some(Json::Null) => Ok(()),
        Some(Json::Int(value)) if *value >= 0 => Ok(()),
        _ => Err(format!(
            "{context}: {key} must be a non-negative integer or null"
        )),
    }
}
