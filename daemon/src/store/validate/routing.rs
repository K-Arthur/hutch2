use crate::json::Json;

use super::shape::{
    require, require_bool, require_const, require_enum, require_enum_array, require_integer,
    require_nullable_integer, require_nullable_number, require_nullable_string, require_object,
    require_string,
};

const PROVIDER_KINDS: &[&str] = &[
    "anthropic",
    "openai",
    "openrouter",
    "ollama",
    "lmstudio",
    "local",
    "other",
];
const LAYERS: &[&str] = &["system", "memory", "skills"];

pub(super) fn validate_decision(payload: &Json) -> Result<(), String> {
    let context = "routing.decision";
    require_object(payload, context)?;
    require_const(payload, "decision", "routed", context)?;
    for key in ["rule_id", "reason", "provider", "model"] {
        require_string(payload, key, context)?;
    }
    require_enum(
        payload,
        "difficulty",
        &["trivial", "standard", "hard"],
        context,
    )?;
    require_enum(
        payload,
        "tier",
        &["frontier", "balanced", "cheap", "local"],
        context,
    )?;
    require_enum(payload, "provider_kind", PROVIDER_KINDS, context)?;
    require_bool(payload, "sticky", context)?;
    require_bool(payload, "zdr", context)?;
    validate_decision_zdr(payload)?;
    validate_decision_arrays(payload)?;
    validate_decision_sources(payload)?;
    validate_decision_needs(payload)?;
    validate_assembly(require(payload, "assembly", context)?)
}

fn validate_decision_zdr(payload: &Json) -> Result<(), String> {
    for key in ["variant", "zdr_scope", "zdr_note"] {
        require_nullable_string(payload, key, "routing.decision")?;
    }
    validate_nullable_string_array(payload, "zdr_excludes", "routing.decision")
}

fn validate_decision_arrays(payload: &Json) -> Result<(), String> {
    validate_string_array(payload, "fallback_chain", "routing.decision")?;
    require_enum_array(
        payload,
        "fallback_triggers",
        &["outage", "rate_limit", "context_error"],
        "routing.decision",
    )?;
    validate_string_array(payload, "fallback_skipped", "routing.decision")
}

fn validate_decision_sources(payload: &Json) -> Result<(), String> {
    let context = "routing.decision";
    match payload.get("routing_object") {
        Some(Json::Null) => {}
        Some(Json::Object(_)) => {}
        Some(_) => {
            return Err(format!(
                "{context}: routing_object must be an object or null"
            ));
        }
        None => return Err(format!("{context}: missing routing_object")),
    }
    require_enum(
        payload,
        "price_source",
        &["provider_models_api", "provider_rate_sheet", "pinned"],
        context,
    )?;
    require_enum(payload, "metadata_source", &["live", "pinned"], context)?;
    for key in ["model_fetched_at", "pinned_note", "reasoning_effort"] {
        require_nullable_string(payload, key, context)?;
    }
    Ok(())
}

fn validate_decision_needs(payload: &Json) -> Result<(), String> {
    let context = "routing.decision";
    let needs = require(payload, "needs", context)?;
    require_object(needs, "needs")?;
    require_bool(needs, "tools", "needs")?;
    require_bool(needs, "structured_outputs", "needs")?;
    match needs.get("min_context") {
        Some(Json::Null) => {}
        Some(Json::Int(value)) if *value >= 0 => {}
        _ => return Err("needs: min_context must be a non-negative integer or null".to_string()),
    }
    require_nullable_string(needs, "modality", "needs")?;
    require_bool(needs, "streaming", "needs")?;
    Ok(())
}

fn validate_assembly(assembly: &Json) -> Result<(), String> {
    require_object(assembly, "assembly")?;
    require_enum_array(assembly, "stable_layers", LAYERS, "assembly")?;
    require_integer(assembly, "volatile_context_layers", 0, "assembly")?;
    Ok(())
}

pub(super) fn validate_fallback(payload: &Json) -> Result<(), String> {
    let context = "routing.fallback";
    require_object(payload, context)?;
    for key in ["reason", "first_choice", "from_model", "to_model"] {
        require_string(payload, key, context)?;
    }
    require_enum(
        payload,
        "trigger",
        &["outage", "rate_limit", "context_error", "other"],
        context,
    )?;
    require_integer(payload, "fallback_index", 1, context)
}

pub(super) fn validate_fallback_served(payload: &Json) -> Result<(), String> {
    let context = "routing.fallback_served";
    require_object(payload, context)?;
    require_integer(payload, "fallback_index", 1, context)?;
    for key in ["first_choice", "model", "served_model"] {
        require_string(payload, key, context)?;
    }
    require_nullable_string(payload, "serving_endpoint", context)?;
    require_nullable_string(payload, "generation_id", context)
}

pub(super) fn validate_cache_measurement(payload: &Json) -> Result<(), String> {
    let context = "cache.measurement";
    require_object(payload, context)?;
    require_string(payload, "provider", context)?;
    require_string(payload, "model", context)?;
    require_nullable_string(payload, "generation_id", context)?;
    require_nullable_string(payload, "serving_endpoint", context)?;
    require_enum(
        payload,
        "mechanism",
        &["explicit", "implicit", "pass_through", "none"],
        context,
    )?;
    require_enum_array(payload, "prefix_layers", LAYERS, context)?;
    require_integer(payload, "prefix_bytes", 0, context)?;
    let sha = payload
        .get("prefix_sha256")
        .and_then(Json::as_str)
        .ok_or_else(|| format!("{context}: prefix_sha256 must be a string"))?;
    if sha.len() != 64 {
        return Err(format!("{context}: prefix_sha256 must be 64 characters"));
    }
    validate_cache_read(payload)
}

fn validate_cache_read(payload: &Json) -> Result<(), String> {
    let context = "cache.measurement";
    require_enum(
        payload,
        "cache_read_state",
        &["measured", "unavailable"],
        context,
    )?;
    require_nullable_integer(payload, "cache_read_tokens", context)?;
    require_nonnegative_nullable_integer(payload, "cache_read_tokens", context)?;
    require_nullable_string(payload, "cache_read_field", context)?;
    require_nullable_number(payload, "cache_rate_per_token", context)?;
    require_nullable_integer(payload, "unpriced_cache_tokens", context)?;
    require_nonnegative_nullable_integer(payload, "unpriced_cache_tokens", context)?;
    super::v1_4::validate_cache_write_fields(payload)
}

fn require_nonnegative_nullable_integer(
    payload: &Json,
    key: &str,
    context: &str,
) -> Result<(), String> {
    match payload.get(key) {
        Some(Json::Int(value)) if *value < 0 => {
            Err(format!("{context}: {key} must not be negative"))
        }
        _ => Ok(()),
    }
}

fn validate_string_array(payload: &Json, key: &str, context: &str) -> Result<(), String> {
    let items = payload
        .get(key)
        .and_then(Json::as_array)
        .ok_or_else(|| format!("{context}: {key} must be an array"))?;
    for item in items {
        if item.as_str().is_none() {
            return Err(format!("{context}: {key} items must be strings"));
        }
    }
    Ok(())
}

fn validate_nullable_string_array(payload: &Json, key: &str, context: &str) -> Result<(), String> {
    match payload.get(key) {
        Some(Json::Null) => Ok(()),
        Some(_) => validate_string_array(payload, key, context),
        None => Err(format!("{context}: missing {key}")),
    }
}
