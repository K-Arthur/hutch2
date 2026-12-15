use crate::json::Json;

use super::shape::{
    optional_nullable_string, require_bool, require_enum, require_integer, require_nonempty,
    require_object, require_string,
};

const ACTION_CLASSES: &[&str] = &[
    "read",
    "write",
    "send",
    "pay",
    "sign",
    "delete",
    "network",
    "execute",
    "install",
    "configure",
    "other",
];
const SCOPE_KINDS: &[&str] = &["app", "path", "domain", "sender", "action_class"];

pub(super) fn validate(payload: &Json, has_run: bool) -> Result<(), String> {
    require_object(payload, "standing_rule")?;
    let event = payload
        .get("event")
        .and_then(Json::as_str)
        .ok_or_else(|| "standing_rule: event must be a string".to_string())?;
    if !["created", "edited", "used", "revoked", "refused"].contains(&event) {
        return Err(format!("standing_rule: event has unknown value {event}"));
    }
    optional_nullable_string(payload, "rule_id", "standing_rule")?;
    let uses_delta = payload
        .get("uses_delta")
        .and_then(Json::as_i64)
        .ok_or_else(|| "standing_rule: uses_delta must be an integer".to_string())?;
    if !(0..=1).contains(&uses_delta) {
        return Err("standing_rule: uses_delta must be 0 or 1".to_string());
    }
    validate_optional_fields(payload)?;
    validate_event_fields(payload, event, uses_delta, has_run)
}

fn validate_optional_fields(payload: &Json) -> Result<(), String> {
    if let Some(value) = payload.get("action_class")
        && !matches!(value, Json::Null)
    {
        require_enum(payload, "action_class", ACTION_CLASSES, "standing_rule")?;
    }
    if let Some(scope) = payload.get("scope")
        && !matches!(scope, Json::Null)
    {
        validate_scope(scope)?;
    }
    optional_nullable_string(payload, "expires_at", "standing_rule")?;
    validate_optional_max_uses(payload)?;
    if let Some(exception) = payload.get("send_exception")
        && !matches!(exception, Json::Null)
    {
        validate_send_exception(exception)?;
    }
    for key in ["actor", "decision_id", "reason_code", "message"] {
        optional_nullable_string(payload, key, "standing_rule")?;
    }
    if let Some(patch) = payload.get("patch")
        && !matches!(patch, Json::Null)
    {
        validate_patch(patch)?;
    }
    Ok(())
}

fn validate_scope(scope: &Json) -> Result<(), String> {
    require_object(scope, "standing_rule.scope")?;
    require_enum(scope, "kind", SCOPE_KINDS, "standing_rule.scope")?;
    require_nonempty(scope, "value", "standing_rule.scope")
}

fn validate_optional_max_uses(payload: &Json) -> Result<(), String> {
    match payload.get("max_uses") {
        None | Some(Json::Null) => Ok(()),
        Some(Json::Int(value)) if (1..=1000).contains(value) => Ok(()),
        Some(_) => Err("standing_rule: max_uses must be between 1 and 1000".to_string()),
    }
}

fn validate_send_exception(exception: &Json) -> Result<(), String> {
    let context = "standing_rule.send_exception";
    require_object(exception, context)?;
    require_nonempty(exception, "thread_id", context)?;
    require_bool(exception, "user_participated", context)?;
    require_bool(exception, "same_recipients", context)?;
    require_integer(exception, "attachment_count", 0, context)?;
    if let Some(recipients) = exception.get("recipients") {
        let items = recipients
            .as_array()
            .ok_or_else(|| format!("{context}: recipients must be an array"))?;
        for item in items {
            if item.as_str().is_none() {
                return Err(format!("{context}: recipients must be strings"));
            }
        }
    }
    Ok(())
}

fn validate_patch(patch: &Json) -> Result<(), String> {
    let context = "standing_rule.patch";
    require_object(patch, context)?;
    match patch.get("scope_kind") {
        None | Some(Json::Null) => {}
        Some(_) => require_enum(patch, "scope_kind", SCOPE_KINDS, context)?,
    }
    for key in ["scope_value", "expires_at"] {
        if !matches!(patch.get(key), None | Some(Json::Null)) {
            require_string(patch, key, context)?;
        }
    }
    match patch.get("max_uses") {
        None | Some(Json::Null) => {}
        Some(Json::Int(value)) if (1..=1000).contains(value) => {}
        Some(_) => return Err(format!("{context}: max_uses must be between 1 and 1000")),
    }
    Ok(())
}

fn validate_event_fields(
    payload: &Json,
    event: &str,
    uses_delta: i64,
    has_run: bool,
) -> Result<(), String> {
    match event {
        "created" => validate_created(payload),
        "edited" => validate_edited(payload, uses_delta),
        "used" => validate_used(payload, uses_delta, has_run),
        "revoked" => {
            require_nonempty(payload, "rule_id", "standing_rule.revoked")?;
            require_zero(uses_delta, "revoked")
        }
        "refused" => validate_refused(payload, uses_delta),
        _ => Err("standing_rule: event has unknown value".to_string()),
    }
}

fn validate_created(payload: &Json) -> Result<(), String> {
    let context = "standing_rule.created";
    require_nonempty(payload, "rule_id", context)?;
    require_nonempty(payload, "action_class", context)?;
    require_required_field(payload, "scope", context)?;
    require_nonempty(payload, "expires_at", context)?;
    require_required_max_uses(payload, context)?;
    require_zero(
        payload
            .get("uses_delta")
            .and_then(Json::as_i64)
            .unwrap_or(1),
        "created",
    )
}

fn validate_edited(payload: &Json, uses_delta: i64) -> Result<(), String> {
    let context = "standing_rule.edited";
    require_nonempty(payload, "rule_id", context)?;
    require_required_field(payload, "scope", context)?;
    require_nonempty(payload, "expires_at", context)?;
    require_required_max_uses(payload, context)?;
    require_required_field(payload, "patch", context)?;
    require_zero(uses_delta, "edited")
}

fn validate_used(payload: &Json, uses_delta: i64, has_run: bool) -> Result<(), String> {
    let context = "standing_rule.used";
    if !has_run {
        return Err("standing_rule.used: run_id and run_seq are required".to_string());
    }
    require_nonempty(payload, "rule_id", context)?;
    require_nonempty(payload, "decision_id", context)?;
    if uses_delta != 1 {
        return Err("standing_rule.used: uses_delta must be 1".to_string());
    }
    Ok(())
}

fn validate_refused(payload: &Json, uses_delta: i64) -> Result<(), String> {
    let context = "standing_rule.refused";
    if !matches!(payload.get("rule_id"), Some(Json::Null)) {
        return Err("standing_rule.refused: rule_id must be null".to_string());
    }
    require_nonempty(payload, "reason_code", context)?;
    require_nonempty(payload, "message", context)?;
    require_zero(uses_delta, "refused")
}

fn require_zero(uses_delta: i64, event: &str) -> Result<(), String> {
    if uses_delta == 0 {
        Ok(())
    } else {
        Err(format!("standing_rule.{event}: uses_delta must be 0"))
    }
}

fn require_required_field(payload: &Json, key: &str, context: &str) -> Result<(), String> {
    match payload.get(key) {
        None | Some(Json::Null) => Err(format!("{context}: missing {key}")),
        Some(_) => Ok(()),
    }
}

fn require_required_max_uses(payload: &Json, context: &str) -> Result<(), String> {
    match payload.get("max_uses") {
        Some(Json::Int(value)) if (1..=1000).contains(value) => Ok(()),
        _ => Err(format!("{context}: missing or invalid max_uses")),
    }
}
