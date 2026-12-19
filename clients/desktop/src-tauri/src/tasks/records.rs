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

/// Derives task fields from a `GET /v1/runs` list item's `origin` summary
/// instead of fetching each run's full detail. Returns `None` for ordinary
/// chat runs, so the chat list only loads details for runs it groups as tasks.
pub fn task_fields_from_run(run: &Value, bots: &BTreeMap<String, Value>) -> Option<TaskFields> {
    let origin = run.get("origin")?;
    let reference = origin.get("ref").and_then(Value::as_str)?;
    if let Some(channel) = reference.strip_prefix("channel:") {
        return channel_run_fields(run, origin, channel);
    }
    let (origin_name, bot, suffix) = reference_fields(reference)?;
    let prompt = run
        .get("prompt")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let title = bot_title(&bot, bots).unwrap_or_else(|| truncate(&prompt, 64));
    let message = if prompt.trim().is_empty() {
        title.clone()
    } else {
        prompt
    };
    Some(TaskFields {
        id: format!("task-{origin_name}-{suffix}"),
        origin: origin_name.to_string(),
        channel: origin_name.to_string(),
        title,
        message,
        bot_id: bot,
    })
}

fn reference_fields(reference: &str) -> Option<(&'static str, String, String)> {
    if let Some(bot) = reference.strip_prefix("schedule:") {
        return Some(("schedule", bot.to_string(), sanitize(bot)));
    }
    if let Some(rest) = reference.strip_prefix("trigger:") {
        return Some((
            "trigger",
            rest.split(':').next().unwrap_or("hutch").to_string(),
            sanitize(rest),
        ));
    }
    None
}

fn channel_run_fields(run: &Value, origin: &Value, channel: &str) -> Option<TaskFields> {
    let job_id = origin
        .get("job_chat_id")
        .and_then(Value::as_str)?
        .to_string();
    if job_id.is_empty() {
        return None;
    }
    let prompt = run.get("prompt").and_then(Value::as_str).unwrap_or("");
    let message = prompt.to_string();
    let bot_id = run
        .get("bot_id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .unwrap_or("hutch")
        .to_string();
    Some(TaskFields {
        id: job_id,
        origin: "channel".to_string(),
        channel: channel.to_string(),
        title: truncate(&message, 64),
        message,
        bot_id,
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
    state_words(&states)
}

/// Aggregates task state from run-list items (oldest to newest) without run
/// details, keeping the existing needs-you > running > latest-failed order.
pub fn task_state_runs(runs: &[&Value]) -> (&'static str, &'static str) {
    let states: Vec<&str> = runs
        .iter()
        .map(|run| run.get("state").and_then(Value::as_str).unwrap_or(""))
        .collect();
    state_words(&states)
}

fn state_words(states: &[&str]) -> (&'static str, &'static str) {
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

/// Sums the run-list cost totals for a task; an unknown-priced run makes the
/// whole task cost blank instead of claiming zero.
pub fn task_cost_runs(runs: &[&Value]) -> String {
    let mut total = 0.0;
    if runs.is_empty() {
        return String::new();
    }
    for run in runs {
        let cost = run.get("cost");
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
    format!("${total:.2}")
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
