use std::collections::BTreeMap;

use serde_json::Value;

pub struct TaskFields {
    pub id: String,
    pub origin: String,
    pub channel: String,
    pub title: String,
    pub message: String,
    pub bot_id: String,
}

pub fn task_fields(detail: &Value, bots: &BTreeMap<String, Value>) -> Option<TaskFields> {
    if let Some(item) = channel_fields(detail) {
        return Some(item);
    }
    let reference = origin_ref(detail)?;
    let (origin, bot_id, suffix) = if let Some(bot) = reference.strip_prefix("schedule:") {
        ("schedule", bot.to_string(), sanitize(bot))
    } else if let Some(rest) = reference.strip_prefix("trigger:") {
        (
            "trigger",
            rest.split(':').next().unwrap_or("hutch").to_string(),
            sanitize(rest),
        )
    } else {
        return None;
    };
    let prompt = prompt(detail);
    let title = bot_title(&bot_id, bots).unwrap_or_else(|| truncate(&prompt, 64));
    let message = if prompt.trim().is_empty() {
        title.clone()
    } else {
        prompt
    };
    Some(TaskFields {
        id: format!("task-{origin}-{suffix}"),
        origin: origin.to_string(),
        channel: origin.to_string(),
        title,
        message,
        bot_id,
    })
}

fn channel_fields(detail: &Value) -> Option<TaskFields> {
    let raw = crate::channel_jobs::channel_record(detail)?;
    let job_id = raw.get("job_chat_id").and_then(Value::as_str)?.to_string();
    if job_id.is_empty() {
        return None;
    }
    let channel = raw
        .get("channel")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let message = raw
        .get("message")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| prompt(detail));
    let title = raw
        .get("title")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| truncate(&message, 64));
    Some(TaskFields {
        id: job_id,
        origin: "channel".to_string(),
        channel,
        title,
        message,
        bot_id: bot_id(detail),
    })
}

pub fn schedule_record(detail: &Value) -> Option<&Value> {
    unmapped_raw(detail, "hutch:scheduler", "schedule run")
}

pub fn trigger_record(detail: &Value) -> Option<&Value> {
    unmapped_raw(detail, "hutch:scheduler", "trigger run")
}

pub fn unmapped_raw<'a>(detail: &'a Value, source: &str, reason: &str) -> Option<&'a Value> {
    detail
        .get("unmapped")?
        .as_array()?
        .iter()
        .find(|record| {
            record.get("source").and_then(Value::as_str) == Some(source)
                && record.get("reason").and_then(Value::as_str) == Some(reason)
        })?
        .get("raw")
}

pub fn origin_ref(detail: &Value) -> Option<String> {
    let started = run_started(detail)?;
    started
        .get("source")
        .and_then(|source| source.get("ref"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

pub fn run_started(detail: &Value) -> Option<&Value> {
    detail
        .get("events")?
        .as_array()?
        .iter()
        .find(|event| event.get("type").and_then(Value::as_str) == Some("run.started"))
}

pub fn prompt(detail: &Value) -> String {
    detail
        .get("run")
        .and_then(|run| run.get("prompt"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_default()
}

pub fn bot_id(detail: &Value) -> String {
    run_started(detail)
        .and_then(|event| event.get("payload"))
        .and_then(|payload| payload.get("bot_id"))
        .and_then(Value::as_str)
        .or_else(|| {
            detail
                .get("run")
                .and_then(|run| run.get("bot_id"))
                .and_then(Value::as_str)
        })
        .unwrap_or("hutch")
        .to_string()
}

pub fn ended_content(detail: &Value) -> Option<String> {
    detail
        .get("events")?
        .as_array()?
        .iter()
        .find(|event| event.get("type").and_then(Value::as_str) == Some("run.ended"))?
        .get("payload")?
        .get("content")?
        .as_str()
        .map(str::to_string)
        .filter(|content| !content.trim().is_empty())
}

pub fn task_state(details: &[&Value]) -> (&'static str, &'static str) {
    let states: Vec<&str> = details.iter().map(|detail| run_state(detail)).collect();
    if states.contains(&"waiting_approval") {
        return ("needs-you", "Waiting for approval");
    }
    if states
        .iter()
        .any(|state| matches!(*state, "starting" | "running"))
    {
        return ("running", "Running");
    }
    if states
        .last()
        .is_some_and(|state| matches!(*state, "failed" | "interrupted"))
    {
        return ("failed", "Failed");
    }
    ("finished", "Finished")
}

pub fn run_state(detail: &Value) -> &str {
    detail
        .get("run")
        .and_then(|run| run.get("state"))
        .and_then(Value::as_str)
        .unwrap_or("")
}

pub fn task_cost(details: &[&Value]) -> String {
    let mut total = 0.0;
    for detail in details {
        let cost = detail.get("run").and_then(|run| run.get("cost"));
        let known = cost
            .and_then(|cost| cost.get("known"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let Some(amount) = cost
            .and_then(|cost| cost.get("amount_usd"))
            .and_then(Value::as_f64)
            .filter(|_| known)
        else {
            return String::new();
        };
        total += amount;
    }
    if details.is_empty() {
        String::new()
    } else {
        format!("${total:.2}")
    }
}

pub fn bot_title(bot_id: &str, bots: &BTreeMap<String, Value>) -> Option<String> {
    let bot = bots.get(bot_id)?;
    let description = bot
        .get("job_description")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let name = bot
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());
    description
        .map(|value| truncate(value, 64))
        .or_else(|| name.map(str::to_string))
}

pub fn sanitize(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    cleaned.trim_matches('-').to_string()
}

pub fn truncate(text: &str, limit: usize) -> String {
    let trimmed = text.trim();
    let characters: Vec<char> = trimmed.chars().collect();
    if characters.len() <= limit {
        return trimmed.to_string();
    }
    let mut title: String = characters
        .into_iter()
        .take(limit.saturating_sub(1))
        .collect();
    title.push('…');
    title
}
