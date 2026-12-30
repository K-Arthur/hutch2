//! Routine triggers (webhook and watcher), result delivery targets and the
//! failure-alert threshold. Delivery targets that this version does not
//! implement are refused with a field error instead of being stored and
//! silently ignored.

use crate::json::Json;

use super::model::{FieldError, MAX_ID};

pub const MAX_TRIGGERS: usize = 8;
pub const DEFAULT_ALERT_AFTER: u32 = 3;
pub const DEFAULT_ALERT_COOLDOWN_SECONDS: u32 = 6 * 3_600;
pub const MIN_ALERT_AFTER: u32 = 1;
pub const MAX_ALERT_AFTER: u32 = 20;
pub const MIN_ALERT_COOLDOWN_SECONDS: u32 = 60;
pub const MAX_ALERT_COOLDOWN_SECONDS: u32 = 7 * 24 * 3_600;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoutineTrigger {
    Webhook { path: String },
    Watcher { source_id: String },
}

impl RoutineTrigger {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Webhook { .. } => "webhook",
            Self::Watcher { .. } => "watcher",
        }
    }

    pub fn to_json(&self) -> Json {
        match self {
            Self::Webhook { path } => Json::object(vec![
                ("kind", Json::string("webhook")),
                ("path", Json::string(path)),
            ]),
            Self::Watcher { source_id } => Json::object(vec![
                ("kind", Json::string("watcher")),
                ("source_id", Json::string(source_id)),
            ]),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub conversation: bool,
    pub feed: bool,
}

impl Default for Delivery {
    fn default() -> Self {
        Self {
            conversation: true,
            feed: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailureAlert {
    pub after_failures: u32,
    pub cooldown_seconds: u32,
}

impl Default for FailureAlert {
    fn default() -> Self {
        Self {
            after_failures: DEFAULT_ALERT_AFTER,
            cooldown_seconds: DEFAULT_ALERT_COOLDOWN_SECONDS,
        }
    }
}

pub fn parse_triggers(value: Option<&Json>) -> Result<Vec<RoutineTrigger>, FieldError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let items = value
        .as_array()
        .ok_or_else(|| FieldError::invalid("triggers", "triggers must be a list"))?;
    if items.len() > MAX_TRIGGERS {
        return Err(FieldError::invalid(
            "triggers",
            format!("a routine may have at most {MAX_TRIGGERS} triggers"),
        ));
    }
    let mut triggers: Vec<RoutineTrigger> = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let trigger = parse_trigger(item, index)?;
        if triggers.iter().any(|seen| seen == &trigger) {
            return Err(FieldError::invalid(
                &format!("triggers[{index}]"),
                "the same trigger is listed twice",
            ));
        }
        triggers.push(trigger);
    }
    Ok(triggers)
}

fn parse_trigger(item: &Json, index: usize) -> Result<RoutineTrigger, FieldError> {
    let Some(object) = item.as_object() else {
        return Err(FieldError::invalid(
            &format!("triggers[{index}]"),
            "a trigger must be an object",
        ));
    };
    let kind = item.get("kind").and_then(Json::as_str).unwrap_or("");
    match kind {
        "webhook" => {
            only_trigger_fields(object, &["kind", "path"], index)?;
            let raw = item
                .get("path")
                .and_then(Json::as_str)
                .map(str::trim)
                .filter(|path| !path.is_empty())
                .ok_or_else(|| {
                    FieldError::invalid(
                        &format!("triggers[{index}].path"),
                        "webhook path must be a non-empty string",
                    )
                })?;
            let path = normalize_webhook_path(raw).ok_or_else(|| {
                FieldError::invalid(
                    &format!("triggers[{index}].path"),
                    "webhook path may use letters, digits, '-', '_', '.' and '/' up to 128 characters",
                )
            })?;
            Ok(RoutineTrigger::Webhook { path })
        }
        "watcher" => {
            only_trigger_fields(object, &["kind", "source_id"], index)?;
            let source_id = item
                .get("source_id")
                .and_then(Json::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty() && id.len() <= MAX_ID)
                .filter(|id| {
                    id.chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
                })
                .ok_or_else(|| {
                    FieldError::invalid(
                        &format!("triggers[{index}].source_id"),
                        "watcher source_id must use letters, digits, '-' or '_' and be at most 64 characters",
                    )
                })?;
            Ok(RoutineTrigger::Watcher {
                source_id: source_id.to_string(),
            })
        }
        other => Err(FieldError::new(
            "trigger_not_supported",
            &format!("triggers[{index}].kind"),
            format!("trigger kind {other:?} is not supported; use webhook or watcher"),
        )),
    }
}

fn only_trigger_fields(
    object: &[(String, Json)],
    allowed: &[&str],
    index: usize,
) -> Result<(), FieldError> {
    if let Some((key, _)) = object
        .iter()
        .find(|(key, _)| !allowed.contains(&key.as_str()))
    {
        return Err(FieldError::new(
            "field_not_supported",
            &format!("triggers[{index}].{key}"),
            format!("{key} is not a field of this trigger kind"),
        ));
    }
    Ok(())
}

/// One leading slash, and only path characters; `None` when it is not safe.
pub fn normalize_webhook_path(path: &str) -> Option<String> {
    let trimmed = path.trim();
    let joined = if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    };
    if joined.len() < 2 || joined.len() > 128 || joined.contains("//") {
        return None;
    }
    let valid = joined
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '/'))
        && !joined.ends_with('/');
    valid.then_some(joined)
}

pub fn triggers_to_json(triggers: &[RoutineTrigger]) -> Json {
    Json::Array(triggers.iter().map(RoutineTrigger::to_json).collect())
}

pub fn parse_delivery(value: Option<&Json>) -> Result<Delivery, FieldError> {
    let default = Delivery::default();
    let Some(value) = value else {
        return Ok(default);
    };
    let Some(object) = value.as_object() else {
        return Err(FieldError::invalid(
            "delivery",
            "delivery must be an object",
        ));
    };
    if let Some((key, _)) = object
        .iter()
        .find(|(key, _)| !matches!(key.as_str(), "conversation" | "feed" | "phone" | "webhook"))
    {
        return Err(FieldError::new(
            "field_not_supported",
            &format!("delivery.{key}"),
            format!("{key} is not a delivery field"),
        ));
    }
    let conversation = optional_bool(
        value,
        "conversation",
        "delivery.conversation",
        default.conversation,
    )?;
    let feed = optional_bool(value, "feed", "delivery.feed", default.feed)?;
    if let Some(phone) = value.get("phone")
        && phone.as_str() != Some("off")
    {
        return Err(FieldError::new(
            "delivery_not_supported",
            "delivery.phone",
            "phone alerts are not in this version; set delivery.phone to off",
        ));
    }
    if let Some(webhook) = value.get("webhook")
        && webhook.as_str() != Some("off")
    {
        return Err(FieldError::new(
            "delivery_not_supported",
            "delivery.webhook",
            "outbound webhook delivery is not in this version; set delivery.webhook to off",
        ));
    }
    Ok(Delivery { conversation, feed })
}

pub fn parse_failure_alert(value: Option<&Json>) -> Result<FailureAlert, FieldError> {
    let default = FailureAlert::default();
    let Some(value) = value else {
        return Ok(default);
    };
    let Some(object) = value.as_object() else {
        return Err(FieldError::invalid(
            "failure_alert",
            "failure_alert must be an object",
        ));
    };
    if let Some((key, _)) = object
        .iter()
        .find(|(key, _)| !matches!(key.as_str(), "after_failures" | "cooldown_seconds"))
    {
        return Err(FieldError::new(
            "field_not_supported",
            &format!("failure_alert.{key}"),
            format!("{key} is not a failure_alert field"),
        ));
    }
    let after_failures = bounded_u32(
        value,
        "after_failures",
        "failure_alert.after_failures",
        MIN_ALERT_AFTER,
        MAX_ALERT_AFTER,
        default.after_failures,
    )?;
    let cooldown_seconds = bounded_u32(
        value,
        "cooldown_seconds",
        "failure_alert.cooldown_seconds",
        MIN_ALERT_COOLDOWN_SECONDS,
        MAX_ALERT_COOLDOWN_SECONDS,
        default.cooldown_seconds,
    )?;
    Ok(FailureAlert {
        after_failures,
        cooldown_seconds,
    })
}

fn optional_bool(value: &Json, key: &str, field: &str, default: bool) -> Result<bool, FieldError> {
    match value.get(key) {
        None => Ok(default),
        Some(item) => item
            .as_bool()
            .ok_or_else(|| FieldError::invalid(field, format!("{field} must be true or false"))),
    }
}

fn bounded_u32(
    value: &Json,
    key: &str,
    field: &str,
    min: u32,
    max: u32,
    default: u32,
) -> Result<u32, FieldError> {
    let Some(item) = value.get(key) else {
        return Ok(default);
    };
    item.as_u32()
        .filter(|number| (min..=max).contains(number))
        .ok_or_else(|| {
            FieldError::invalid(
                field,
                format!("{field} must be a whole number from {min} to {max}"),
            )
        })
}

pub fn delivery_to_json(delivery: &Delivery) -> Json {
    Json::object(vec![
        ("conversation", Json::from(delivery.conversation)),
        ("feed", Json::from(delivery.feed)),
        ("phone", Json::string("off")),
        ("webhook", Json::string("off")),
    ])
}

pub fn failure_alert_to_json(alert: &FailureAlert) -> Json {
    Json::object(vec![
        ("after_failures", Json::from(alert.after_failures)),
        ("cooldown_seconds", Json::from(alert.cooldown_seconds)),
    ])
}
