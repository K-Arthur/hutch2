use hutch_policy::{ActionClass, RuleState, Scope, SendException};

use crate::json::Json;

use super::Inner;
use super::spec::parse_scope_kind;

pub(super) fn replay<'a>(
    records: impl IntoIterator<Item = &'a Json>,
    inner: &mut Inner,
) -> Result<(), String> {
    for record in records {
        if record.get("type").and_then(Json::as_str) != Some("standing_rule") {
            continue;
        }
        let payload = record
            .get("payload")
            .ok_or_else(|| "standing_rule record has no payload".to_string())?;
        apply_payload(payload, record, inner)?;
    }
    Ok(())
}

fn apply_payload(payload: &Json, record: &Json, inner: &mut Inner) -> Result<(), String> {
    let occurred_at = text(record, "occurred_at")?;
    match payload.get("event").and_then(Json::as_str) {
        Some("created") => apply_created(payload, &occurred_at, inner),
        Some("edited") => apply_edited(payload, &occurred_at, inner),
        Some("used") => apply_used(payload, inner),
        Some("revoked") => apply_revoked(payload, &occurred_at, inner),
        Some("refused") => Ok(()),
        Some(other) => Err(format!("unknown standing_rule event {other}")),
        None => Err("standing_rule payload has no event".to_string()),
    }
}

fn apply_created(payload: &Json, occurred_at: &str, inner: &mut Inner) -> Result<(), String> {
    let id = text(payload, "rule_id")?;
    let action_class = ActionClass::parse(&text(payload, "action_class")?)
        .ok_or_else(|| "standing_rule.created has an unknown action_class".to_string())?;
    let scope = parse_scope(payload.get("scope"))?;
    let exception = parse_send_exception(payload.get("send_exception"))?;
    inner.rules.insert(
        id.clone(),
        super::RuleView {
            id,
            action_class,
            scope,
            expires_at: text(payload, "expires_at")?,
            max_uses: integer(payload, "max_uses")?,
            uses_used: 0,
            state: RuleState::Active,
            send_exception: exception,
            created_at: occurred_at.to_string(),
            updated_at: occurred_at.to_string(),
            revoked_at: None,
        },
    );
    Ok(())
}

fn apply_edited(payload: &Json, occurred_at: &str, inner: &mut Inner) -> Result<(), String> {
    let id = text(payload, "rule_id")?;
    let Some(rule) = inner.rules.get_mut(&id) else {
        return Err(format!("edited event names unknown rule {id}"));
    };
    if let Some(scope) = payload.get("scope")
        && !matches!(scope, Json::Null)
    {
        rule.scope = parse_scope(Some(scope))?;
    }
    if let Some(expires_at) = payload.get("expires_at").and_then(Json::as_str) {
        rule.expires_at = expires_at.to_string();
    }
    if payload.get("max_uses").and_then(Json::as_u32).is_some() {
        rule.max_uses = integer(payload, "max_uses")?;
    }
    rule.updated_at = occurred_at.to_string();
    Ok(())
}

fn apply_revoked(payload: &Json, occurred_at: &str, inner: &mut Inner) -> Result<(), String> {
    let id = text(payload, "rule_id")?;
    let Some(rule) = inner.rules.get_mut(&id) else {
        return Err(format!("revoked event names unknown rule {id}"));
    };
    rule.state = RuleState::Revoked;
    rule.revoked_at = Some(occurred_at.to_string());
    rule.updated_at = occurred_at.to_string();
    Ok(())
}

fn apply_used(payload: &Json, inner: &mut Inner) -> Result<(), String> {
    let id = text(payload, "rule_id")?;
    let Some(rule) = inner.rules.get_mut(&id) else {
        return Err(format!("used event names unknown rule {id}"));
    };
    let delta = payload
        .get("uses_delta")
        .and_then(Json::as_u32)
        .unwrap_or(1);
    rule.uses_used = rule.uses_used.saturating_add(delta);
    Ok(())
}

fn parse_scope(value: Option<&Json>) -> Result<Scope, String> {
    let scope = value
        .filter(|value| !matches!(value, Json::Null))
        .ok_or_else(|| "standing_rule scope is missing".to_string())?;
    let kind = parse_scope_kind(&text(scope, "kind")?).map_err(|error| error.message)?;
    Ok(Scope {
        kind,
        value: text(scope, "value")?,
    })
}

fn parse_send_exception(value: Option<&Json>) -> Result<Option<SendException>, String> {
    let Some(value) = value.filter(|value| !matches!(value, Json::Null)) else {
        return Ok(None);
    };
    Ok(Some(SendException {
        thread_id: text(value, "thread_id")?,
        user_participated: boolean(value, "user_participated")?,
        same_recipients: boolean(value, "same_recipients")?,
        attachment_count: integer(value, "attachment_count")?,
    }))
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
