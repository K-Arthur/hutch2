//! Decision and standing-rule request parsing for the approval routes.

use crate::json::Json;
use crate::policy::{RuleSpec, SendExceptionSpec};

use super::super::problem::Problem;

pub(super) fn parse_decision(body: &Json) -> Result<(&str, Option<RuleSpec>), Problem> {
    let object = body
        .as_object()
        .ok_or_else(|| Problem::new("invalid_body", "the body must be an object"))?;
    reject_unknown(object, &["decision", "note", "standing_rule"])?;
    let decision = body
        .get("decision")
        .and_then(Json::as_str)
        .ok_or_else(|| Problem::new("decision_required", "decision is required"))?;
    if !matches!(
        decision,
        "approve_once" | "approve_class" | "allow_run" | "deny"
    ) {
        return Err(Problem::new(
            "invalid_decision",
            format!("unknown approval decision {decision}"),
        ));
    }
    let rule = match body.get("standing_rule") {
        None | Some(Json::Null) => None,
        Some(rule) if decision == "approve_class" => Some(parse_rule(rule, false)?),
        Some(_) => {
            return Err(Problem::new(
                "invalid_standing_rule",
                "a standing rule is only valid with approve_class; one-time decisions never persist",
            ));
        }
    };
    Ok((decision, rule))
}

pub(super) fn parse_rule(rule: &Json, require_class: bool) -> Result<RuleSpec, Problem> {
    let object = rule
        .as_object()
        .ok_or_else(|| Problem::new("invalid_standing_rule", "standing_rule must be an object"))?;
    reject_unknown(
        object,
        &[
            "action_class",
            "scope_kind",
            "scope_value",
            "expires_at",
            "max_uses",
            "send_exception",
        ],
    )?;
    let action_class = text(rule, "action_class").unwrap_or_default();
    if require_class && action_class.is_empty() {
        return Err(Problem::new(
            "invalid_standing_rule",
            "action_class is required",
        ));
    }
    let scope_kind = text(rule, "scope_kind")
        .ok_or_else(|| Problem::new("invalid_standing_rule", "scope_kind is required"))?;
    let scope_value = text(rule, "scope_value")
        .ok_or_else(|| Problem::new("invalid_standing_rule", "scope_value is required"))?;
    let expires_at = text(rule, "expires_at")
        .ok_or_else(|| Problem::new("invalid_standing_rule", "expires_at is required"))?;
    let max_uses = rule
        .get("max_uses")
        .and_then(Json::as_u32)
        .ok_or_else(|| Problem::new("invalid_standing_rule", "max_uses is required"))?;
    let send_exception = match rule.get("send_exception") {
        None | Some(Json::Null) => None,
        Some(value) => Some(parse_send_exception(value)?),
    };
    Ok(RuleSpec {
        action_class,
        scope_kind,
        scope_value,
        expires_at,
        max_uses,
        send_exception,
    })
}

fn parse_send_exception(value: &Json) -> Result<SendExceptionSpec, Problem> {
    let object = value
        .as_object()
        .ok_or_else(|| Problem::new("invalid_standing_rule", "send_exception must be an object"))?;
    reject_unknown(
        object,
        &[
            "thread_id",
            "user_participated",
            "same_recipients",
            "attachment_count",
            "recipients",
        ],
    )?;
    let recipients = value
        .get("recipients")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    Ok(SendExceptionSpec {
        thread_id: text(value, "thread_id")
            .ok_or_else(|| Problem::new("invalid_standing_rule", "thread_id is required"))?,
        user_participated: value
            .get("user_participated")
            .and_then(Json::as_bool)
            .ok_or_else(|| {
                Problem::new("invalid_standing_rule", "user_participated is required")
            })?,
        same_recipients: value
            .get("same_recipients")
            .and_then(Json::as_bool)
            .ok_or_else(|| Problem::new("invalid_standing_rule", "same_recipients is required"))?,
        attachment_count: value
            .get("attachment_count")
            .and_then(Json::as_u32)
            .ok_or_else(|| Problem::new("invalid_standing_rule", "attachment_count is required"))?,
        recipients,
    })
}

pub(super) fn text(value: &Json, key: &str) -> Option<String> {
    value.get(key).and_then(Json::as_str).map(str::to_string)
}

pub(super) fn reject_unknown(object: &[(String, Json)], allowed: &[&str]) -> Result<(), Problem> {
    for (key, _) in object {
        if !allowed.contains(&key.as_str()) {
            return Err(Problem::new(
                "unknown_field",
                format!("unknown field {key}"),
            ));
        }
    }
    Ok(())
}
