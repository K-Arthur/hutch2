//! Helpers for the terminal routine editor: trigger and step list edits
//! and the numeric retry/alert fields.

use serde_json::{Value, json};

use super::editor::{KINDS, first_step, number_text, text};

pub(super) fn format_seconds_as_hours(seconds: u64) -> String {
    if seconds.is_multiple_of(3600) {
        (seconds / 3600).to_string()
    } else {
        format!("{}", seconds as f64 / 3600.0)
    }
}

pub(super) fn parse_backoff(text: &str) -> Result<Vec<u32>, String> {
    let values: Result<Vec<u32>, _> = text
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::parse)
        .collect();
    match values {
        Ok(list) if !list.is_empty() => Ok(list),
        _ => Err("backoff seconds must be numbers separated by commas".to_string()),
    }
}

pub(super) fn edit_wait(steps: &mut Vec<Value>, seconds: &str) -> Result<(), String> {
    let position = steps
        .iter()
        .position(|step| step.get("kind").and_then(Value::as_str) == Some("wait"));
    if seconds.is_empty() {
        steps.retain(|step| step.get("kind").and_then(Value::as_str) != Some("wait"));
        return Ok(());
    }
    let seconds: u32 = seconds
        .parse()
        .map_err(|_| "wait needs a whole number of seconds".to_string())?;
    let step = json!({"kind": "wait", "seconds": seconds});
    match position {
        Some(index) => steps[index] = step,
        None => {
            let after = steps
                .iter()
                .rposition(|step| step.get("kind").and_then(Value::as_str) == Some("agent_turn"))
                .map(|index| index + 1)
                .unwrap_or(0);
            steps.insert(after.min(steps.len()), step);
        }
    }
    Ok(())
}

pub(super) fn edit_condition(steps: &mut Vec<Value>, url: &str) {
    if url.is_empty() {
        steps.retain(|step| step.get("kind").and_then(Value::as_str) != Some("condition"));
        return;
    }
    let step = json!({"kind": "condition", "check": "page_changed", "url": url});
    if let Some(index) = steps
        .iter()
        .position(|step| step.get("kind").and_then(Value::as_str) == Some("condition"))
    {
        steps[index] = step;
    } else {
        let after = steps
            .iter()
            .rposition(|step| {
                matches!(
                    step.get("kind").and_then(Value::as_str),
                    Some("agent_turn" | "wait")
                )
            })
            .map(|index| index + 1)
            .unwrap_or(0);
        steps.insert(after.min(steps.len()), step);
    }
}

pub(super) fn edit_notify(steps: &mut Vec<Value>, text: &str) {
    let position = steps
        .iter()
        .position(|step| step.get("kind").and_then(Value::as_str) == Some("notify"));
    if let Some(index) = position {
        if text.is_empty() {
            if let Some(step) = steps[index].as_object_mut() {
                step.remove("text");
            }
        } else {
            steps[index]["text"] = json!(text);
        }
    } else if !text.is_empty() {
        steps.push(json!({"kind": "notify", "text": text}));
    }
}

pub(super) fn edit_trigger(triggers: &mut Vec<Value>, kind: &str, field: &str, value: &str) {
    let position = triggers
        .iter()
        .position(|trigger| trigger.get("kind").and_then(Value::as_str) == Some(kind));
    match (value.is_empty(), position) {
        (true, Some(index)) => {
            triggers.remove(index);
        }
        (false, Some(index)) => triggers[index][field] = json!(value),
        (false, None) => triggers.push(json!({"kind": kind, field: value})),
        (true, None) => {}
    }
}

pub(super) fn schedule_fields(raw: &Value) -> (usize, String, String) {
    let schedule = raw.get("schedule").cloned().unwrap_or(Value::Null);
    let kind_name = text(&schedule, "kind");
    let kind = KINDS.iter().position(|k| *k == kind_name).unwrap_or(0);
    let (first, second) = match kind_name.as_str() {
        "cron" => (text(&schedule, "expression"), text(&schedule, "timezone")),
        "every" => (
            number_text(schedule.get("seconds")),
            text(&schedule, "starts_at"),
        ),
        "at" => (text(&schedule, "at"), String::new()),
        _ => (String::new(), String::new()),
    };
    (kind, first, second)
}

pub(super) fn trigger_field(raw: &Value, kind: &str, field: &str) -> String {
    raw.get("triggers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|trigger| trigger.get("kind").and_then(Value::as_str) == Some(kind))
        .map(|trigger| text(trigger, field))
        .unwrap_or_default()
}

pub(super) fn step_field(raw: &Value, kind: &str, field: &str) -> String {
    first_step(raw, kind)
        .map(|step| text(step, field))
        .unwrap_or_default()
}

pub(super) fn number_or(value: Option<&Value>, default: &str) -> String {
    value
        .and_then(Value::as_u64)
        .map(|n| n.to_string())
        .unwrap_or_else(|| default.to_string())
}

pub(super) fn backoff_text(retry: &Value) -> String {
    let values: Vec<String> = retry
        .get("backoff_seconds")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_u64)
                .map(|v| v.to_string())
                .collect()
        })
        .unwrap_or_default();
    if values.is_empty() {
        "30, 120, 600".to_string()
    } else {
        values.join(", ")
    }
}
