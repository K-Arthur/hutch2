use hutch_policy::{ActionClass, RuleState, Scope, SendException};

use crate::json::{self, Json};

use super::Inner;
use super::spec::parse_scope_kind;

pub(super) fn replay(text: &str, inner: &mut Inner) -> Result<(), String> {
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let event = json::parse(line)
            .map_err(|error| format!("standing rules line {}: {error}", index + 1))?;
        apply_event(&event, inner)
            .map_err(|error| format!("standing rules line {}: {error}", index + 1))?;
    }
    Ok(())
}

fn apply_event(event: &Json, inner: &mut Inner) -> Result<(), String> {
    match event.get("event").and_then(Json::as_str) {
        Some("created") => apply_created(event, inner),
        Some("edited") => apply_edited(event, inner),
        Some("revoked") => apply_revoked(event, inner),
        Some("used") => apply_used(event, inner),
        Some("refused") => Ok(()),
        Some(other) => Err(format!("unknown rule event {other}")),
        None => Err("rule event has no kind".to_string()),
    }
}

fn apply_created(event: &Json, inner: &mut Inner) -> Result<(), String> {
    let id = text(event, "rule_id")?;
    let spec = event
        .get("spec")
        .ok_or_else(|| "created event has no spec".to_string())?;
    let action_class = ActionClass::parse(&text(spec, "action_class")?)
        .ok_or_else(|| "created event has an unknown action class".to_string())?;
    let kind = parse_scope_kind(&text(spec, "scope_kind")?).map_err(|error| error.message)?;
    let exception = match spec.get("send_exception") {
        Some(Json::Null) | None => None,
        Some(value) => Some(SendException {
            thread_id: text(value, "thread_id")?,
            user_participated: boolean(value, "user_participated")?,
            same_recipients: boolean(value, "same_recipients")?,
            attachment_count: integer(value, "attachment_count")?,
        }),
    };
    let now = text(event, "recorded_at")?;
    inner.rules.insert(
        id.clone(),
        super::RuleView {
            id,
            action_class,
            scope: Scope {
                kind,
                value: text(spec, "scope_value")?,
            },
            expires_at: text(spec, "expires_at")?,
            max_uses: integer(spec, "max_uses")?,
            uses_used: 0,
            state: RuleState::Active,
            send_exception: exception,
            created_at: now.clone(),
            updated_at: now,
            revoked_at: None,
        },
    );
    Ok(())
}

fn apply_edited(event: &Json, inner: &mut Inner) -> Result<(), String> {
    let id = text(event, "rule_id")?;
    let Some(rule) = inner.rules.get_mut(&id) else {
        return Err(format!("edited event names unknown rule {id}"));
    };
    if event.get("scope_kind").and_then(Json::as_str).is_some() {
        rule.scope.kind =
            parse_scope_kind(&text(event, "scope_kind")?).map_err(|error| error.message)?;
    }
    if let Some(value) = event.get("scope_value").and_then(Json::as_str) {
        rule.scope.value = value.to_string();
    }
    if let Some(value) = event.get("expires_at").and_then(Json::as_str) {
        rule.expires_at = value.to_string();
    }
    if event.get("max_uses").is_some() {
        rule.max_uses = integer(event, "max_uses")?;
    }
    rule.updated_at = text(event, "recorded_at")?;
    Ok(())
}

fn apply_revoked(event: &Json, inner: &mut Inner) -> Result<(), String> {
    let id = text(event, "rule_id")?;
    let Some(rule) = inner.rules.get_mut(&id) else {
        return Err(format!("revoked event names unknown rule {id}"));
    };
    let now = text(event, "recorded_at")?;
    rule.state = RuleState::Revoked;
    rule.revoked_at = Some(now.clone());
    rule.updated_at = now;
    Ok(())
}

fn apply_used(event: &Json, inner: &mut Inner) -> Result<(), String> {
    let id = text(event, "rule_id")?;
    let Some(rule) = inner.rules.get_mut(&id) else {
        return Err(format!("used event names unknown rule {id}"));
    };
    rule.uses_used += 1;
    Ok(())
}

fn text(value: &Json, key: &str) -> Result<String, String> {
    value
        .get(key)
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("missing {key}"))
}

fn boolean(value: &Json, key: &str) -> Result<bool, String> {
    value
        .get(key)
        .and_then(Json::as_bool)
        .ok_or_else(|| format!("missing {key}"))
}

fn integer(value: &Json, key: &str) -> Result<u32, String> {
    value
        .get(key)
        .and_then(Json::as_u32)
        .ok_or_else(|| format!("missing {key}"))
}
