use crate::json::Json;

use super::shape::{
    require, require_bool, require_const, require_enum, require_integer, require_nonempty,
    require_number, require_object, require_string,
};

pub(super) fn validate_context_condense(payload: &Json) -> Result<(), String> {
    require_enum(
        payload,
        "event",
        &["context.condense", "context.condense.blocked"],
        "context.condense",
    )?;
    match payload.get("event").and_then(Json::as_str) {
        Some("context.condense") => validate_condense_fired(payload),
        _ => validate_condense_blocked(payload),
    }
}

fn validate_condense_fired(payload: &Json) -> Result<(), String> {
    let context = "context.condense";
    let threshold = require(payload, "threshold", context)?;
    require_object(threshold, "threshold")?;
    require_const(
        threshold,
        "basis",
        "fraction_of_context_length",
        "threshold",
    )?;
    require_number(threshold, "fraction", 0.0, "threshold")?;
    require_integer(threshold, "context_length", 1, "threshold")?;
    require_integer(threshold, "threshold_tokens", 1, "threshold")?;
    for field in [
        "before_tokens",
        "after_tokens",
        "before_bytes",
        "after_bytes",
        "original_tokens",
        "layer_one_tokens",
    ] {
        require_integer(payload, field, 0, context)?;
    }
    require_integer(payload, "chunks", 1, context)?;
    require_integer(payload, "request_cap_tokens", 1, context)?;
    let span = require(payload, "span", context)?;
    validate_condense_span(span)?;
    let model = require(payload, "model_used", context)?;
    require_object(model, "model_used")?;
    require_string(model, "provider", "model_used")?;
    require_string(model, "model", "model_used")?;
    Ok(())
}

fn validate_condense_span(span: &Json) -> Result<(), String> {
    require_object(span, "span")?;
    require_integer(span, "index", 0, "span")?;
    require_integer(span, "messages", 0, "span")?;
    require_string(span, "source_sha256", "span")?;
    Ok(())
}

fn validate_condense_blocked(payload: &Json) -> Result<(), String> {
    let context = "context.condense.blocked";
    require_const(payload, "step", "condenser", context)?;
    if !require_bool(payload, "blocked", context)? {
        return Err(format!("{context}: blocked must be true"));
    }
    require_enum(
        payload,
        "kind",
        &[
            "condense_cap",
            "run_budget",
            "provider_billing",
            "housekeeping_route",
            "housekeeping_provider",
        ],
        context,
    )?;
    if !require_bool(payload, "resumable", context)? {
        return Err(format!("{context}: resumable must be true"));
    }
    require_string(payload, "why", context)?;
    require_string(payload, "plain_language", context)?;
    require_object(
        require(payload, "housekeeping_route", context)?,
        "housekeeping_route",
    )?;
    validate_blocked_check(payload, "first_check", context)?;
    let diagnostic = require(payload, "diagnostic", context)?;
    validate_diagnostic(diagnostic, context)?;
    Ok(())
}

fn validate_blocked_check(payload: &Json, field: &str, context: &str) -> Result<(), String> {
    require_enum(
        payload,
        field,
        &["housekeeping_route", "run_budget", "condense_cap"],
        context,
    )
}

fn validate_diagnostic(diagnostic: &Json, context: &str) -> Result<(), String> {
    require_object(diagnostic, "diagnostic")?;
    validate_blocked_check(diagnostic, "first_check", "diagnostic")?;
    let checks = diagnostic
        .get("checks")
        .and_then(Json::as_array)
        .ok_or_else(|| format!("{context}: diagnostic.checks must be an array"))?;
    let allowed = [
        "housekeeping_route",
        "run_budget",
        "provider_allowance",
        "condense_cap",
    ];
    for check in checks {
        match check.as_str() {
            Some(value) if allowed.contains(&value) => {}
            _ => return Err(format!("{context}: diagnostic.checks has an unknown value")),
        }
    }
    Ok(())
}

pub(super) fn validate_pairing(payload: &Json) -> Result<(), String> {
    for key in ["token", "public_key", "private_key", "code", "qr", "qr_svg"] {
        if payload.get(key).is_some() {
            return Err(format!("pairing: payload must not carry {key}"));
        }
    }
    require_enum(
        payload,
        "event",
        &["session_created", "paired", "device_removed"],
        "pairing",
    )?;
    match payload.get("event").and_then(Json::as_str) {
        Some("session_created") => validate_pairing_session(payload),
        Some("paired") => validate_pairing_paired(payload),
        _ => validate_pairing_removed(payload),
    }
}

fn validate_pairing_session(payload: &Json) -> Result<(), String> {
    require_nonempty(payload, "session_id", "pairing")?;
    require_string(payload, "expires_at", "pairing")?;
    Ok(())
}

fn validate_pairing_paired(payload: &Json) -> Result<(), String> {
    require_nonempty(payload, "device_id", "pairing")?;
    require_string(payload, "platform", "pairing")?;
    require_string(payload, "device_name", "pairing")?;
    require_string(payload, "paired_at", "pairing")?;
    Ok(())
}

fn validate_pairing_removed(payload: &Json) -> Result<(), String> {
    require_nonempty(payload, "device_id", "pairing")?;
    Ok(())
}
